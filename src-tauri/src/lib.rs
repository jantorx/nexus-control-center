pub mod commands;
pub mod core;
pub mod error;
pub mod models;
pub mod security;
pub mod software;
pub mod state;
pub mod system;

use tracing_subscriber::EnvFilter;

use crate::state::AppState;

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("nexus=info,nexus_lib=info,warn"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    let app_state = AppState::new();

    tauri::Builder::default()
        .manage(app_state)
        .setup(|app| {
            if let Err(err) = crate::core::initialize_app(app.handle()) {
                tracing::error!("Failed to initialize NEXUS core services: {err}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Core, Settings, Telemetry Control, Terminal, Automation & AI (23)
            commands::core::get_app_bootstrap,
            commands::core::get_settings,
            commands::core::update_settings,
            commands::core::get_monitoring_state,
            commands::core::set_monitoring_mode,
            commands::core::get_metrics_history,
            commands::core::get_audit_log,
            commands::core::terminal_spawn,
            commands::core::terminal_write,
            commands::core::terminal_resize,
            commands::core::terminal_close,
            commands::core::terminal_list_sessions,
            commands::core::list_automation_tasks,
            commands::core::create_automation_task,
            commands::core::update_automation_task,
            commands::core::delete_automation_task,
            commands::core::run_automation_task_now,
            commands::core::list_automation_runs,
            commands::core::get_ai_status,
            commands::core::ai_send_message,
            commands::core::ai_list_messages,
            commands::core::ai_clear_session,
            commands::core::open_path_safely,
            // System Telemetry, Processes, Services & Network (13)
            commands::system::get_host_info,
            commands::system::get_system_metrics,
            commands::system::list_processes,
            commands::system::get_process_detail,
            commands::system::send_process_signal,
            commands::system::set_process_priority,
            commands::system::list_services,
            commands::system::get_service_detail,
            commands::system::control_service,
            commands::system::get_service_logs,
            commands::system::get_network_overview,
            commands::system::list_network_connections,
            commands::system::run_network_diagnostic,
            // Software Library, Installers, Packages & Storage (17)
            commands::software::get_software_library,
            commands::software::get_software_detail,
            commands::software::launch_software,
            commands::software::plan_software_uninstall,
            commands::software::execute_software_uninstall,
            commands::software::scan_downloaded_installers,
            commands::software::plan_installer_action,
            commands::software::execute_installer_action,
            commands::software::get_package_managers,
            commands::software::search_packages,
            commands::software::check_package_updates,
            commands::software::plan_package_operation,
            commands::software::execute_package_operation,
            commands::software::get_storage_overview,
            commands::software::scan_cleanup_candidates,
            commands::software::plan_cleanup,
            commands::software::execute_cleanup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NEXUS Tauri application");
}
