//! Optional, local-first, provider-independent AI Assistant.
//!
//! - 100% disabled by default (zero external network calls unless explicitly enabled).
//! - Supports Ollama (local), OpenAI / OpenAI-compatible, Anthropic, and Gemini endpoints.
//! - Stores API keys securely via `secret-tool` (freedesktop Secret Service) with strict
//!   `0600` fallback file `~/.local/share/nexus/.credentials.json` — NEVER in SQLite or logs.
//! - NEVER executes commands automatically; only returns inspectable suggested commands.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use reqwest::Client;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::core::audit::{record_audit_entry, redact_audit_text};
use crate::core::db::{ensure_private_dir, now_ms, with_db};
use crate::error::{NexusError, NexusResult};
use crate::models::{
    AiActionSuggestion, AiChatMessage, AiChatRequest, AiChatResponse, AiContextScope, AiProvider,
    AiRole, AiStatus,
};
use crate::state::AppState;

const CREDENTIALS_FILENAME: &str = ".credentials.json";
const SECRET_SERVICE_NAME: &str = "io.github.nexuslinux.nexus";
const SECRET_KIND_KEY: &str = "ai_api_key";
const MAX_PROMPT_CHARS: usize = 32_000;
const MAX_HISTORY_MESSAGES: usize = 20;

const SYSTEM_PROMPT: &str = "You are the optional Linux Diagnostics Assistant inside NEXUS — Linux Control Center. \
Provide concise, accurate, vendor-neutral Linux troubleshooting and system explanations. \
When suggesting terminal commands, place them inside fenced ```bash code blocks and clearly explain what each command does. \
Never assume commands are executed automatically — NEXUS strictly requires the user to inspect and run any command manually.";

/// Detected wire protocol for configured AI endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireProtocol {
    Disabled,
    Ollama,
    OpenAi,
    Anthropic,
    Gemini,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialsFile {
    ai_api_key: Option<String>,
}

/// Validate an AI endpoint URL against SSRF, disallowed schemes, private/metadata IPs, and obfuscated IPs.
/// Delegates directly to [`crate::security::validate_ai_endpoint`].
pub fn validate_ai_endpoint(raw_url: &str) -> NexusResult<()> {
    crate::security::validate_ai_endpoint(raw_url).map(|_| ())
}

fn extract_host(authority: &str) -> &str {
    if let Some(after_bracket) = authority.strip_prefix('[') {
        after_bracket.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    }
}

/// Determine wire protocol from provider enum and endpoint URL.
pub fn detect_wire_protocol(provider: AiProvider, endpoint_url: &str) -> WireProtocol {
    match provider {
        AiProvider::Disabled => WireProtocol::Disabled,
        AiProvider::Ollama => WireProtocol::Ollama,
        AiProvider::OpenaiCompatible => {
            let lower = endpoint_url.trim().to_ascii_lowercase();
            if lower.contains("api.anthropic.com") {
                WireProtocol::Anthropic
            } else if lower.contains("generativelanguage.googleapis.com")
                && !lower.contains("/openai")
            {
                WireProtocol::Gemini
            } else {
                WireProtocol::OpenAi
            }
        }
    }
}

fn is_loopback_endpoint(endpoint_url: &str) -> bool {
    let rest = endpoint_url
        .trim()
        .strip_prefix("https://")
        .or_else(|| endpoint_url.trim().strip_prefix("http://"))
        .unwrap_or("");
    let authority = rest.split('/').next().unwrap_or("");
    let host = extract_host(authority).to_ascii_lowercase();
    host == "127.0.0.1" || host == "localhost" || host == "::1"
}

// ============================================================================
// Secure API Key Storage (`secret-tool` primary + `0600` fallback file)
// ============================================================================

fn credentials_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CREDENTIALS_FILENAME)
}

fn secret_tool_command() -> Option<Command> {
    if cfg!(test) || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let bin = crate::security::resolve_binary_path("secret-tool").ok()?;
    let mut cmd = Command::new(bin);
    for var in crate::security::DANGEROUS_ENV_VARS {
        cmd.env_remove(var);
    }
    cmd.env("LC_ALL", "C").env("LANG", "C");
    Some(cmd)
}

/// Store the AI provider API key securely (freedesktop Secret Service or `0600` credentials file).
pub fn store_api_key(data_dir: &Path, api_key: &str) -> NexusResult<()> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return clear_api_key(data_dir);
    }

    if let Some(mut cmd) = secret_tool_command() {
        if let Ok(mut child) = cmd
            .args([
                "store",
                "--label=NEXUS AI API Key",
                "service",
                SECRET_SERVICE_NAME,
                "kind",
                SECRET_KIND_KEY,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(trimmed.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    // Remove fallback file so only Secret Service stores the secret.
                    let _ = std::fs::remove_file(credentials_path(data_dir));
                    return Ok(());
                }
            }
        }
    }

    // Fallback: strict 0600 file inside private data_dir.
    ensure_private_dir(data_dir)?;
    let path = credentials_path(data_dir);
    let payload = serde_json::to_string_pretty(&CredentialsFile {
        ai_api_key: Some(trimmed.to_string()),
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&path, payload)?;
    }

    Ok(())
}

/// Load the stored AI API key from Secret Service or fallback `0600` credentials file.
pub fn load_api_key(data_dir: &Path) -> Option<String> {
    if let Some(mut cmd) = secret_tool_command() {
        if let Ok(output) = cmd
            .args(["lookup", "service", SECRET_SERVICE_NAME, "kind", SECRET_KIND_KEY])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if output.status.success() {
                let key = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !key.is_empty() {
                    return Some(key);
                }
            }
        }
    }

    let path = credentials_path(data_dir);
    let raw = std::fs::read_to_string(path).ok()?;
    let parsed: CredentialsFile = serde_json::from_str(&raw).ok()?;
    parsed
        .ai_api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// Return `true` if a non-empty AI API key is currently stored.
pub fn has_api_key(data_dir: &Path) -> bool {
    load_api_key(data_dir).is_some()
}

/// Clear any stored AI API key from both Secret Service and fallback credentials file.
pub fn clear_api_key(data_dir: &Path) -> NexusResult<()> {
    if let Some(mut cmd) = secret_tool_command() {
        let _ = cmd
            .args(["clear", "service", SECRET_SERVICE_NAME, "kind", SECRET_KIND_KEY])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    let path = credentials_path(data_dir);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

// ============================================================================
// AI Status, Chat Persistence, Context Builder & Provider Formatting
// ============================================================================

fn build_http_client(timeout_secs: u64) -> NexusResult<Client> {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("NEXUS/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| NexusError::NetworkError {
            message: "Failed to construct HTTP client".to_string(),
            details: Some(err.to_string()),
        })
}

/// Check honest status and reachability of the optional AI Assistant without ever failing
/// the app when AI is disabled.
pub async fn get_ai_status(state: &AppState) -> NexusResult<AiStatus> {
    let settings = state.current_settings();
    let ai = settings.ai;

    if !ai.enabled || ai.provider == AiProvider::Disabled {
        return Ok(AiStatus {
            enabled: false,
            provider: AiProvider::Disabled,
            model: ai.model,
            endpoint_url: ai.endpoint_url,
            reachable: false,
            status_message:
                "AI Assistant is disabled. NEXUS works 100% locally without AI.".to_string(),
        });
    }

    if let Err(err) = validate_ai_endpoint(&ai.endpoint_url) {
        return Ok(AiStatus {
            enabled: true,
            provider: ai.provider,
            model: ai.model,
            endpoint_url: ai.endpoint_url,
            reachable: false,
            status_message: err.message_str().to_string(),
        });
    }

    let protocol = detect_wire_protocol(ai.provider, &ai.endpoint_url);
    let client = build_http_client(3)?;
    let base = ai.endpoint_url.trim_end_matches('/').to_string();

    match protocol {
        WireProtocol::Disabled => Ok(AiStatus {
            enabled: false,
            provider: AiProvider::Disabled,
            model: ai.model,
            endpoint_url: ai.endpoint_url,
            reachable: false,
            status_message: "AI Assistant is disabled.".to_string(),
        }),
        WireProtocol::Ollama => {
            let probe_url = format!("{base}/api/tags");
            match client.get(&probe_url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let body = resp.json::<Value>().await.unwrap_or(Value::Null);
                    let model_found = body["models"]
                        .as_array()
                        .map(|arr| {
                            arr.iter().any(|m| {
                                m["name"]
                                    .as_str()
                                    .map(|n| n == ai.model || n.starts_with(&format!("{}:", ai.model)))
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                    let status_message = if model_found {
                        format!("Connected to local Ollama ({})", ai.model)
                    } else {
                        format!(
                            "Ollama reachable at {base}, but model '{}' was not listed in /api/tags",
                            ai.model
                        )
                    };
                    Ok(AiStatus {
                        enabled: true,
                        provider: ai.provider,
                        model: ai.model,
                        endpoint_url: ai.endpoint_url,
                        reachable: true,
                        status_message,
                    })
                }
                Ok(resp) => Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: false,
                    status_message: format!(
                        "Ollama responded with HTTP {}",
                        resp.status().as_u16()
                    ),
                }),
                Err(_) => Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: false,
                    status_message: format!(
                        "Cannot reach Ollama at {base} — ensure the Ollama daemon is running."
                    ),
                }),
            }
        }
        WireProtocol::OpenAi | WireProtocol::Anthropic | WireProtocol::Gemini => {
            let api_key = load_api_key(&state.data_dir);
            if api_key.is_none() && !is_loopback_endpoint(&base) {
                return Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: false,
                    status_message:
                        "API key not configured. Add an API key in Settings to connect.".to_string(),
                });
            }

            let probe_req = match protocol {
                WireProtocol::Anthropic => {
                    let url = if base.ends_with("/v1") {
                        format!("{base}/models")
                    } else {
                        format!("{base}/v1/models")
                    };
                    let mut req = client
                        .get(url)
                        .header("anthropic-version", "2023-06-01");
                    if let Some(ref key) = api_key {
                        req = req.header("x-api-key", key);
                    }
                    req
                }
                WireProtocol::Gemini => {
                    let url = format!("{base}/models");
                    let mut req = client.get(url);
                    if let Some(ref key) = api_key {
                        req = req.header("x-goog-api-key", key);
                    }
                    req
                }
                _ => {
                    let url = if base.ends_with("/v1") {
                        format!("{base}/models")
                    } else if base.ends_with("/chat/completions") {
                        base.trim_end_matches("/chat/completions")
                            .to_string()
                            + "/models"
                    } else {
                        format!("{base}/v1/models")
                    };
                    let mut req = client.get(url);
                    if let Some(ref key) = api_key {
                        req = req.bearer_auth(key);
                    }
                    req
                }
            };

            match probe_req.send().await {
                Ok(resp) if resp.status().is_success() => Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: true,
                    status_message: format!("Provider endpoint reachable ({base})"),
                }),
                Ok(resp) => Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: false,
                    status_message: format!(
                        "Provider returned HTTP {} during connectivity check",
                        resp.status().as_u16()
                    ),
                }),
                Err(_) => Ok(AiStatus {
                    enabled: true,
                    provider: ai.provider,
                    model: ai.model,
                    endpoint_url: ai.endpoint_url,
                    reachable: false,
                    status_message: format!("Could not reach AI endpoint at {base}"),
                }),
            }
        }
    }
}

fn validate_session_id(session_id: &str) -> NexusResult<String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(NexusError::validation(
            "AI session ID must be between 1 and 128 characters",
        ));
    }
    let valid = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid {
        return Err(NexusError::validation(
            "AI session ID contains disallowed characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn role_to_str(role: AiRole) -> &'static str {
    match role {
        AiRole::User => "user",
        AiRole::Assistant => "assistant",
        AiRole::System => "system",
    }
}

fn parse_role(raw: &str) -> AiRole {
    match raw {
        "user" => AiRole::User,
        "system" => AiRole::System,
        _ => AiRole::Assistant,
    }
}

fn scope_to_str(scope: AiContextScope) -> &'static str {
    match scope {
        AiContextScope::None => "none",
        AiContextScope::HostSummary => "hostSummary",
        AiContextScope::MetricsSnapshot => "metricsSnapshot",
        AiContextScope::StorageSummary => "storageSummary",
        AiContextScope::ServiceIssues => "serviceIssues",
    }
}

fn parse_scope(raw: &str) -> Option<AiContextScope> {
    match raw {
        "none" => Some(AiContextScope::None),
        "hostSummary" => Some(AiContextScope::HostSummary),
        "metricsSnapshot" => Some(AiContextScope::MetricsSnapshot),
        "storageSummary" => Some(AiContextScope::StorageSummary),
        "serviceIssues" => Some(AiContextScope::ServiceIssues),
        _ => None,
    }
}

/// Build an opt-in, redacted diagnostic context snippet ONLY for the explicitly requested scope.
pub fn build_context_snippet(state: &AppState, scope: AiContextScope) -> Option<String> {
    let raw = match scope {
        AiContextScope::None => return None,
        AiContextScope::HostSummary => {
            let mut lines = vec!["[Opt-In Host Summary]".to_string()];
            if let Ok(os_release) = std::fs::read_to_string("/etc/os-release") {
                for line in os_release.lines() {
                    if line.starts_with("PRETTY_NAME=") || line.starts_with("ID=") {
                        lines.push(line.to_string());
                    }
                }
            }
            if let Ok(kernel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
                lines.push(format!("Kernel: {}", kernel.trim()));
            }
            lines.push(format!("Arch: {}", std::env::consts::ARCH));
            if let Ok(uptime) = std::fs::read_to_string("/proc/uptime") {
                if let Some(secs) = uptime.split_whitespace().next() {
                    lines.push(format!("UptimeSeconds: {secs}"));
                }
            }
            lines.join("\n")
        }
        AiContextScope::MetricsSnapshot => {
            let latest = state
                .latest_metrics
                .read()
                .ok()
                .and_then(|guard| guard.clone());
            match latest {
                Some(snap) => format!(
                    "[Opt-In Metrics Snapshot]\nCPU: {:.1}%\nMemory: {:.1}% ({} / {} MiB)\nSwap Used: {} MiB\nLoadAvg: {:.2} {:.2} {:.2}\nProcesses: {}\nGPUs: {}",
                    snap.cpu.total_usage_percent,
                    snap.memory.usage_percent,
                    snap.memory.used_bytes / (1024 * 1024),
                    snap.memory.total_bytes / (1024 * 1024),
                    snap.memory.swap_used_bytes / (1024 * 1024),
                    snap.load_average[0],
                    snap.load_average[1],
                    snap.load_average[2],
                    snap.process_count,
                    snap.gpus.len()
                ),
                None => "[Opt-In Metrics Snapshot]\nNo live metrics sample captured yet."
                    .to_string(),
            }
        }
        AiContextScope::StorageSummary => {
            let latest = state
                .latest_metrics
                .read()
                .ok()
                .and_then(|guard| guard.clone());
            match latest {
                Some(snap) if !snap.mounts.is_empty() => {
                    let mut lines = vec!["[Opt-In Storage Summary]".to_string()];
                    for mount in snap.mounts.iter().take(8) {
                        lines.push(format!(
                            "{} ({}) — {:.1}% used ({:.1} GiB free / {:.1} GiB total)",
                            mount.mount_point,
                            mount.filesystem,
                            mount.usage_percent,
                            mount.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                            mount.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                        ));
                    }
                    lines.join("\n")
                }
                _ => "[Opt-In Storage Summary]\nMount telemetry not yet available.".to_string(),
            }
        }
        AiContextScope::ServiceIssues => {
            let mut lines = vec!["[Opt-In Service Issues]".to_string()];
            if Path::new("/run/systemd/system").exists() {
                if let Ok(output) = Command::new("systemctl")
                    .args(["--failed", "--no-pager", "--no-legend"])
                    .env("LC_ALL", "C")
                    .stdin(Stdio::null())
                    .output()
                {
                    let text = String::from_utf8_lossy(&output.stdout);
                    let failed: Vec<&str> =
                        text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                    if failed.is_empty() {
                        lines.push("No failed systemd services reported.".to_string());
                    } else {
                        for line in failed.into_iter().take(15) {
                            lines.push(line.to_string());
                        }
                    }
                } else {
                    lines.push("Unable to query systemctl.".to_string());
                }
            } else {
                lines.push("systemd is not active on this host.".to_string());
            }
            lines.join("\n")
        }
    };

    Some(redact_audit_text(&raw))
}

/// Format an Ollama `/api/chat` JSON payload.
pub fn build_ollama_payload(
    model: &str,
    system_prompt: &str,
    history: &[(AiRole, String)],
    user_prompt: &str,
) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
    for (role, content) in history {
        messages.push(json!({ "role": role_to_str(*role), "content": content }));
    }
    messages.push(json!({ "role": "user", "content": user_prompt }));

    json!({
        "model": model,
        "messages": messages,
        "stream": false
    })
}

/// Format an OpenAI / OpenAI-compatible `/v1/chat/completions` JSON payload.
pub fn build_openai_payload(
    model: &str,
    system_prompt: &str,
    history: &[(AiRole, String)],
    user_prompt: &str,
    max_tokens: u32,
) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
    for (role, content) in history {
        messages.push(json!({ "role": role_to_str(*role), "content": content }));
    }
    messages.push(json!({ "role": "user", "content": user_prompt }));

    json!({
        "model": model,
        "messages": messages,
        "max_tokens": max_tokens.clamp(256, 8192),
        "temperature": 0.2
    })
}

/// Format an Anthropic Messages API `/v1/messages` JSON payload.
pub fn build_anthropic_payload(
    model: &str,
    system_prompt: &str,
    history: &[(AiRole, String)],
    user_prompt: &str,
    max_tokens: u32,
) -> Value {
    let mut messages = Vec::new();
    for (role, content) in history {
        if *role != AiRole::System {
            messages.push(json!({ "role": role_to_str(*role), "content": content }));
        }
    }
    messages.push(json!({ "role": "user", "content": user_prompt }));

    json!({
        "model": model,
        "system": system_prompt,
        "messages": messages,
        "max_tokens": max_tokens.clamp(256, 8192)
    })
}

/// Format a Google Gemini `:generateContent` JSON payload.
pub fn build_gemini_payload(
    system_prompt: &str,
    history: &[(AiRole, String)],
    user_prompt: &str,
    max_tokens: u32,
) -> Value {
    let mut contents = Vec::new();
    for (role, content) in history {
        if *role != AiRole::System {
            let gemini_role = if *role == AiRole::Assistant {
                "model"
            } else {
                "user"
            };
            contents.push(json!({
                "role": gemini_role,
                "parts": [{ "text": content }]
            }));
        }
    }
    contents.push(json!({
        "role": "user",
        "parts": [{ "text": user_prompt }]
    }));

    json!({
        "system_instruction": { "parts": [{ "text": system_prompt }] },
        "contents": contents,
        "generationConfig": {
            "maxOutputTokens": max_tokens.clamp(256, 8192),
            "temperature": 0.2
        }
    })
}

/// Extract copy-only command previews from fenced shell code blocks in assistant markdown.
/// Suggestions are purely informational and are NEVER auto-executed.
pub fn extract_command_suggestions(markdown: &str) -> Vec<AiActionSuggestion> {
    let mut suggestions = Vec::new();
    let mut in_shell_block = false;
    let mut current_block = Vec::new();

    for line in markdown.lines() {
        let trimmed = line.trim();
        if let Some(lang) = trimmed.strip_prefix("```") {
            if !in_shell_block {
                let lang_clean = lang.trim().to_ascii_lowercase();
                if matches!(lang_clean.as_str(), "bash" | "sh" | "zsh" | "shell" | "") {
                    in_shell_block = true;
                    current_block.clear();
                }
            } else {
                in_shell_block = false;
                let command_preview = current_block
                    .iter()
                    .map(|l: &String| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join(" && ");
                if !command_preview.is_empty() && suggestions.len() < 5 {
                    suggestions.push(AiActionSuggestion {
                        label: format!("Suggested Command #{}", suggestions.len() + 1),
                        module: "terminal".to_string(),
                        description:
                            "Inspect and copy manually into the Integrated Terminal (never auto-executed)."
                                .to_string(),
                        command_preview: Some(command_preview),
                    });
                }
                current_block.clear();
            }
        } else if in_shell_block {
            current_block.push(line.to_string());
        }
    }

    suggestions
}

/// Send a user prompt to the configured optional AI provider and persist the exchange.
pub async fn ai_send_message(
    state: &AppState,
    request: AiChatRequest,
) -> NexusResult<AiChatResponse> {
    let session_id = validate_session_id(&request.session_id)?;
    let prompt = request.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(NexusError::validation(
            "Prompt must be non-empty and at most 32,000 characters",
        ));
    }

    let settings = state.current_settings();
    let ai = settings.ai;
    if !ai.enabled || ai.provider == AiProvider::Disabled {
        return Err(NexusError::validation(
            "AI Assistant is disabled. Configure an AI provider in Settings to enable chat.",
        ));
    }
    validate_ai_endpoint(&ai.endpoint_url)?;

    let protocol = detect_wire_protocol(ai.provider, &ai.endpoint_url);
    let api_key = load_api_key(&state.data_dir);
    let base = ai.endpoint_url.trim_end_matches('/');

    if matches!(
        protocol,
        WireProtocol::OpenAi | WireProtocol::Anthropic | WireProtocol::Gemini
    ) && api_key.is_none()
        && !is_loopback_endpoint(base)
    {
        return Err(NexusError::permission_denied(
            "No API key configured for remote AI provider. Configure it in Settings first.",
        ));
    }

    // Load recent conversation history BEFORE inserting the current prompt.
    let prior_messages = ai_list_messages(state, session_id.clone())?;
    let start_idx = prior_messages.len().saturating_sub(MAX_HISTORY_MESSAGES);
    let history: Vec<(AiRole, String)> = prior_messages[start_idx..]
        .iter()
        .map(|m| (m.role, m.content.clone()))
        .collect();

    // Build opt-in system context snippet.
    let effective_system_prompt = match build_context_snippet(state, request.context_scope) {
        Some(ctx) => format!("{SYSTEM_PROMPT}\n\n{ctx}"),
        None => SYSTEM_PROMPT.to_string(),
    };

    let user_message = AiChatMessage {
        id: uuid::Uuid::new_v4().to_string(),
        session_id: session_id.clone(),
        role: AiRole::User,
        content: prompt.clone(),
        context_scope: Some(request.context_scope),
        suggestions: Vec::new(),
        created_at_ms: now_ms(),
    };
    persist_ai_message(state, &user_message)?;

    let client = build_http_client(45)?;
    let assistant_text = match protocol {
        WireProtocol::Disabled => {
            return Err(NexusError::validation("AI Assistant is disabled"));
        }
        WireProtocol::Ollama => {
            let url = format!("{base}/api/chat");
            let payload =
                build_ollama_payload(&ai.model, &effective_system_prompt, &history, &prompt);
            let resp = client
                .post(&url)
                .json(&payload)
                .send()
                .await
                .map_err(|err| NexusError::NetworkError {
                    message: format!("Failed to reach Ollama at {base}"),
                    details: Some(err.to_string()),
                })?;
            parse_ollama_http_response(resp).await?
        }
        WireProtocol::OpenAi => {
            let url = if base.ends_with("/chat/completions") {
                base.to_string()
            } else if base.ends_with("/v1") {
                format!("{base}/chat/completions")
            } else {
                format!("{base}/v1/chat/completions")
            };
            let payload = build_openai_payload(
                &ai.model,
                &effective_system_prompt,
                &history,
                &prompt,
                ai.max_context_tokens,
            );
            let mut req = client.post(&url).json(&payload);
            if let Some(ref key) = api_key {
                req = req.bearer_auth(key);
            }
            let resp = req.send().await.map_err(|err| NexusError::NetworkError {
                message: "AI provider request failed".to_string(),
                details: Some(redact_audit_text(&err.to_string())),
            })?;
            parse_openai_http_response(resp).await?
        }
        WireProtocol::Anthropic => {
            let url = if base.ends_with("/messages") {
                base.to_string()
            } else if base.ends_with("/v1") {
                format!("{base}/messages")
            } else {
                format!("{base}/v1/messages")
            };
            let payload = build_anthropic_payload(
                &ai.model,
                &effective_system_prompt,
                &history,
                &prompt,
                ai.max_context_tokens,
            );
            let mut req = client
                .post(&url)
                .header("anthropic-version", "2023-06-01")
                .json(&payload);
            if let Some(ref key) = api_key {
                req = req.header("x-api-key", key);
            }
            let resp = req.send().await.map_err(|err| NexusError::NetworkError {
                message: "Anthropic API request failed".to_string(),
                details: Some(redact_audit_text(&err.to_string())),
            })?;
            parse_anthropic_http_response(resp).await?
        }
        WireProtocol::Gemini => {
            let model_clean = ai.model.trim_start_matches("models/");
            let url = format!("{base}/models/{model_clean}:generateContent");
            let payload = build_gemini_payload(
                &effective_system_prompt,
                &history,
                &prompt,
                ai.max_context_tokens,
            );
            let mut req = client.post(&url).json(&payload);
            if let Some(ref key) = api_key {
                req = req.header("x-goog-api-key", key);
            }
            let resp = req.send().await.map_err(|err| NexusError::NetworkError {
                message: "Gemini API request failed".to_string(),
                details: Some(redact_audit_text(&err.to_string())),
            })?;
            parse_gemini_http_response(resp).await?
        }
    };

    let suggestions = extract_command_suggestions(&assistant_text);
    let assistant_message = AiChatMessage {
        id: uuid::Uuid::new_v4().to_string(),
        session_id: session_id.clone(),
        role: AiRole::Assistant,
        content: assistant_text,
        context_scope: Some(request.context_scope),
        suggestions,
        created_at_ms: now_ms(),
    };
    persist_ai_message(state, &assistant_message)?;

    record_audit_entry(
        state,
        "ai",
        "send_message",
        &format!("{protocol:?}"),
        false,
        "success",
        Some(&format!(
            "model={}, contextScope={}",
            ai.model,
            scope_to_str(request.context_scope)
        )),
    );

    Ok(AiChatResponse {
        user_message,
        assistant_message,
    })
}

async fn parse_ollama_http_response(resp: reqwest::Response) -> NexusResult<String> {
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|err| {
        NexusError::parse("Failed to decode Ollama JSON response", Some(err.to_string()))
    })?;
    if !status.is_success() {
        let msg = body["error"].as_str().unwrap_or("Ollama request failed");
        return Err(NexusError::NetworkError {
            message: format!("Ollama returned HTTP {}: {msg}", status.as_u16()),
            details: None,
        });
    }
    extract_ollama_text(&body)
}

fn extract_ollama_text(body: &Value) -> NexusResult<String> {
    body["message"]["content"]
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| NexusError::parse("Ollama response missing message.content", None))
}

async fn parse_openai_http_response(resp: reqwest::Response) -> NexusResult<String> {
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|err| {
        NexusError::parse(
            "Failed to decode OpenAI-compatible JSON response",
            Some(err.to_string()),
        )
    })?;
    if !status.is_success() {
        let msg = body["error"]["message"]
            .as_str()
            .unwrap_or("Provider returned an error");
        return Err(NexusError::NetworkError {
            message: format!("AI provider returned HTTP {}: {msg}", status.as_u16()),
            details: None,
        });
    }
    extract_openai_text(&body)
}

fn extract_openai_text(body: &Value) -> NexusResult<String> {
    body["choices"][0]["message"]["content"]
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| {
            NexusError::parse("Provider response missing choices[0].message.content", None)
        })
}

async fn parse_anthropic_http_response(resp: reqwest::Response) -> NexusResult<String> {
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|err| {
        NexusError::parse(
            "Failed to decode Anthropic JSON response",
            Some(err.to_string()),
        )
    })?;
    if !status.is_success() {
        let msg = body["error"]["message"]
            .as_str()
            .unwrap_or("Anthropic returned an error");
        return Err(NexusError::NetworkError {
            message: format!("Anthropic returned HTTP {}: {msg}", status.as_u16()),
            details: None,
        });
    }
    extract_anthropic_text(&body)
}

fn extract_anthropic_text(body: &Value) -> NexusResult<String> {
    let text = body["content"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if text.is_empty() {
        return Err(NexusError::parse(
            "Anthropic response contained no text blocks",
            None,
        ));
    }
    Ok(text)
}

async fn parse_gemini_http_response(resp: reqwest::Response) -> NexusResult<String> {
    let status = resp.status();
    let body: Value = resp.json().await.map_err(|err| {
        NexusError::parse("Failed to decode Gemini JSON response", Some(err.to_string()))
    })?;
    if !status.is_success() {
        let msg = body["error"]["message"]
            .as_str()
            .unwrap_or("Gemini returned an error");
        return Err(NexusError::NetworkError {
            message: format!("Gemini returned HTTP {}: {msg}", status.as_u16()),
            details: None,
        });
    }
    extract_gemini_text(&body)
}

fn extract_gemini_text(body: &Value) -> NexusResult<String> {
    let text = body["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if text.is_empty() {
        return Err(NexusError::parse(
            "Gemini response contained no candidate text",
            None,
        ));
    }
    Ok(text)
}

fn persist_ai_message(state: &AppState, msg: &AiChatMessage) -> NexusResult<()> {
    let suggestions_json = serde_json::to_string(&msg.suggestions)?;
    let scope_str = msg.context_scope.map(scope_to_str);

    with_db(state, |conn| {
        conn.execute(
            "INSERT INTO ai_messages (id, session_id, role, content, context_scope, suggestions_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                msg.id,
                msg.session_id,
                role_to_str(msg.role),
                msg.content,
                scope_str,
                suggestions_json,
                msg.created_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// List persisted conversation messages for `session_id` ordered chronologically.
pub fn ai_list_messages(
    state: &AppState,
    session_id: String,
) -> NexusResult<Vec<AiChatMessage>> {
    let clean_id = validate_session_id(&session_id)?;
    with_db(state, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, session_id, role, content, context_scope, suggestions_json, created_at
             FROM ai_messages
             WHERE session_id = ?1
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![clean_id], |row| {
            let role_raw: String = row.get(2)?;
            let scope_raw: Option<String> = row.get(4)?;
            let suggestions_raw: String = row.get(5)?;
            let suggestions: Vec<AiActionSuggestion> =
                serde_json::from_str(&suggestions_raw).unwrap_or_default();
            Ok(AiChatMessage {
                id: row.get(0)?,
                session_id: row.get(1)?,
                role: parse_role(&role_raw),
                content: row.get(3)?,
                context_scope: scope_raw.as_deref().and_then(parse_scope),
                suggestions,
                created_at_ms: row.get(6)?,
            })
        })?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    })
}

/// Clear all persisted messages belonging to `session_id`.
pub fn ai_clear_session(state: &AppState, session_id: String) -> NexusResult<()> {
    let clean_id = validate_session_id(&session_id)?;
    with_db(state, |conn| {
        conn.execute(
            "DELETE FROM ai_messages WHERE session_id = ?1",
            params![clean_id],
        )?;
        Ok(())
    })?;

    record_audit_entry(
        state,
        "ai",
        "clear_session",
        &clean_id,
        false,
        "success",
        None,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::init_in_memory_db_in_state;

    #[test]
    fn validates_ai_endpoints_and_blocks_ssrf() {
        assert!(validate_ai_endpoint("http://127.0.0.1:11434").is_ok());
        assert!(validate_ai_endpoint("http://localhost:11434").is_ok());
        assert!(validate_ai_endpoint("https://api.openai.com/v1").is_ok());
        assert!(validate_ai_endpoint("https://api.anthropic.com/v1").is_ok());

        // Must block file://, metadata IPs, and non-loopback plaintext HTTP.
        assert!(validate_ai_endpoint("file:///etc/passwd").is_err());
        assert!(validate_ai_endpoint("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_ai_endpoint("https://169.254.169.254/").is_err());
        assert!(validate_ai_endpoint("http://api.openai.com/v1").is_err());
    }

    #[tokio::test]
    async fn disabled_ai_status_requires_zero_network_and_blocks_chat() {
        let state = AppState::new();
        init_in_memory_db_in_state(&state).expect("init test db");

        let status = get_ai_status(&state).await.expect("get disabled status");
        assert!(!status.enabled);
        assert_eq!(status.provider, AiProvider::Disabled);
        assert!(!status.reachable);
        assert!(status.status_message.contains("100% locally"));

        let err = ai_send_message(
            &state,
            AiChatRequest {
                session_id: "default".to_string(),
                prompt: "Why is my fan loud?".to_string(),
                context_scope: AiContextScope::None,
            },
        )
        .await;
        assert!(err.is_err());
    }

    #[test]
    fn formats_provider_payloads_and_extracts_copy_only_suggestions() {
        assert_eq!(
            detect_wire_protocol(AiProvider::Ollama, "http://127.0.0.1:11434"),
            WireProtocol::Ollama
        );
        assert_eq!(
            detect_wire_protocol(AiProvider::OpenaiCompatible, "https://api.openai.com/v1"),
            WireProtocol::OpenAi
        );
        assert_eq!(
            detect_wire_protocol(AiProvider::OpenaiCompatible, "https://api.anthropic.com/v1"),
            WireProtocol::Anthropic
        );
        assert_eq!(
            detect_wire_protocol(
                AiProvider::OpenaiCompatible,
                "https://generativelanguage.googleapis.com/v1beta"
            ),
            WireProtocol::Gemini
        );

        let ollama = build_ollama_payload("llama3.2", SYSTEM_PROMPT, &[], "check load");
        assert_eq!(ollama["model"], "llama3.2");
        assert_eq!(ollama["stream"], false);
        assert_eq!(ollama["messages"][1]["content"], "check load");

        let openai = build_openai_payload("gpt-4o-mini", SYSTEM_PROMPT, &[], "check disk", 2048);
        assert_eq!(openai["model"], "gpt-4o-mini");
        assert_eq!(openai["max_tokens"], 2048);

        let anthropic = build_anthropic_payload(
            "claude-sonnet-4-20250514",
            SYSTEM_PROMPT,
            &[],
            "check journal",
            2048,
        );
        assert_eq!(anthropic["system"], SYSTEM_PROMPT);
        assert_eq!(anthropic["messages"][0]["role"], "user");

        let gemini = build_gemini_payload(SYSTEM_PROMPT, &[], "check memory", 2048);
        assert_eq!(gemini["contents"][0]["parts"][0]["text"], "check memory");

        let markdown = "Inspect recent errors with:\n```bash\njournalctl -p err -n 20\n```\n";
        let suggestions = extract_command_suggestions(markdown);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(
            suggestions[0].command_preview.as_deref(),
            Some("journalctl -p err -n 20")
        );

        // Verify all 4 provider JSON response extractors cleanly decode replies.
        assert_eq!(
            extract_ollama_text(&json!({ "message": { "content": "ollama reply" } }))
                .expect("ollama decode"),
            "ollama reply"
        );
        assert_eq!(
            extract_openai_text(&json!({
                "choices": [{ "message": { "content": "openai reply" } }]
            }))
            .expect("openai decode"),
            "openai reply"
        );
        assert_eq!(
            extract_anthropic_text(&json!({
                "content": [{ "type": "text", "text": "anthropic reply" }]
            }))
            .expect("anthropic decode"),
            "anthropic reply"
        );
        assert_eq!(
            extract_gemini_text(&json!({
                "candidates": [{ "content": { "parts": [{ "text": "gemini reply" }] } }]
            }))
            .expect("gemini decode"),
            "gemini reply"
        );
    }

    #[test]
    fn credentials_file_enforces_strict_0600_permissions() {
        let temp_dir =
            std::env::temp_dir().join(format!("nexus-cred-test-{}", uuid::Uuid::new_v4()));
        store_api_key(&temp_dir, "sk-secret-unit-test").expect("store api key");
        assert!(has_api_key(&temp_dir));
        assert_eq!(
            load_api_key(&temp_dir).as_deref(),
            Some("sk-secret-unit-test")
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(credentials_path(&temp_dir))
                .expect("stat creds file")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        clear_api_key(&temp_dir).expect("clear api key");
        assert!(!has_api_key(&temp_dir));
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn persists_and_clears_ai_session_messages() {
        let state = AppState::new();
        init_in_memory_db_in_state(&state).expect("init test db");

        let msg = AiChatMessage {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: "sess-1".to_string(),
            role: AiRole::User,
            content: "Explain systemd journald".to_string(),
            context_scope: Some(AiContextScope::HostSummary),
            suggestions: Vec::new(),
            created_at_ms: now_ms(),
        };
        persist_ai_message(&state, &msg).expect("persist message");

        let list = ai_list_messages(&state, "sess-1".to_string()).expect("list messages");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].content, "Explain systemd journald");
        assert_eq!(list[0].context_scope, Some(AiContextScope::HostSummary));

        ai_clear_session(&state, "sess-1".to_string()).expect("clear session");
        assert!(ai_list_messages(&state, "sess-1".to_string())
            .expect("list empty")
            .is_empty());
    }
}
