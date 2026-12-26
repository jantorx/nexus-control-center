use tauri::State;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    CleanupExecutionResult, CleanupPlan, CleanupScanResult, InstallerActionKind,
    InstallerActionPlan, InstallerScanResult, PackageManagerStatus, PackageOperationKind,
    PackageOperationPlan, PackageOperationRequest, PackageOperationResult, PackageSearchQuery,
    PackageSearchResult, SoftwareAppDetail, SoftwareLaunchResult, SoftwareLibrarySnapshot,
    SoftwareSource, StorageOverview, UninstallPlan, UninstallRequest, UninstallResult,
    UpdateSummary,
};
use crate::state::AppState;

// --- Unified Software Library (Module 2) ---

#[tauri::command]
pub async fn get_software_library(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> NexusResult<SoftwareLibrarySnapshot> {
    let _ = (state, force_refresh);
    Err(NexusError::not_implemented("software::get_software_library"))
}

#[tauri::command]
pub async fn get_software_detail(
    state: State<'_, AppState>,
    canonical_id: String,
) -> NexusResult<SoftwareAppDetail> {
    let _ = (state, canonical_id);
    Err(NexusError::not_implemented("software::get_software_detail"))
}

#[tauri::command]
pub async fn launch_software(
    state: State<'_, AppState>,
    canonical_id: String,
    source: Option<SoftwareSource>,
) -> NexusResult<SoftwareLaunchResult> {
    let _ = (state, canonical_id, source);
    Err(NexusError::not_implemented("software::launch_software"))
}

#[tauri::command]
pub async fn plan_software_uninstall(
    state: State<'_, AppState>,
    canonical_id: String,
    source: SoftwareSource,
    package_id: String,
) -> NexusResult<UninstallPlan> {
    let _ = (state, canonical_id, source, package_id);
    Err(NexusError::not_implemented(
        "software::plan_software_uninstall",
    ))
}

#[tauri::command]
pub async fn execute_software_uninstall(
    state: State<'_, AppState>,
    request: UninstallRequest,
) -> NexusResult<UninstallResult> {
    let _ = (state, request);
    Err(NexusError::not_implemented(
        "software::execute_software_uninstall",
    ))
}

// --- Downloaded Installers (Module 3) ---

#[tauri::command]
pub async fn scan_downloaded_installers(
    state: State<'_, AppState>,
    extra_dirs: Option<Vec<String>>,
) -> NexusResult<InstallerScanResult> {
    let _ = (state, extra_dirs);
    Err(NexusError::not_implemented(
        "software::scan_downloaded_installers",
    ))
}

#[tauri::command]
pub async fn plan_installer_action(
    state: State<'_, AppState>,
    installer_id: String,
    action: InstallerActionKind,
) -> NexusResult<InstallerActionPlan> {
    let _ = (state, installer_id, action);
    Err(NexusError::not_implemented(
        "software::plan_installer_action",
    ))
}

#[tauri::command]
pub async fn execute_installer_action(
    state: State<'_, AppState>,
    installer_id: String,
    action: InstallerActionKind,
    plan_hash: String,
) -> NexusResult<PackageOperationResult> {
    let _ = (state, installer_id, action, plan_hash);
    Err(NexusError::not_implemented(
        "software::execute_installer_action",
    ))
}

// --- System Packages & Package Center (Modules 4 & 5) ---

#[tauri::command]
pub async fn get_package_managers(
    state: State<'_, AppState>,
) -> NexusResult<Vec<PackageManagerStatus>> {
    let _ = state;
    Err(NexusError::not_implemented("software::get_package_managers"))
}

#[tauri::command]
pub async fn search_packages(
    state: State<'_, AppState>,
    query: PackageSearchQuery,
) -> NexusResult<PackageSearchResult> {
    let _ = (state, query);
    Err(NexusError::not_implemented("software::search_packages"))
}

#[tauri::command]
pub async fn check_package_updates(
    state: State<'_, AppState>,
    force_sync: Option<bool>,
) -> NexusResult<UpdateSummary> {
    let _ = (state, force_sync);
    Err(NexusError::not_implemented(
        "software::check_package_updates",
    ))
}

#[tauri::command]
pub async fn plan_package_operation(
    state: State<'_, AppState>,
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: Vec<String>,
) -> NexusResult<PackageOperationPlan> {
    let _ = (state, kind, source, packages);
    Err(NexusError::not_implemented(
        "software::plan_package_operation",
    ))
}

#[tauri::command]
pub async fn execute_package_operation(
    state: State<'_, AppState>,
    request: PackageOperationRequest,
) -> NexusResult<PackageOperationResult> {
    let _ = (state, request);
    Err(NexusError::not_implemented(
        "software::execute_package_operation",
    ))
}

// --- Storage Accounting & Cleanup (Module 6) ---

#[tauri::command]
pub async fn get_storage_overview(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> NexusResult<StorageOverview> {
    let _ = (state, force_refresh);
    Err(NexusError::not_implemented("software::get_storage_overview"))
}

#[tauri::command]
pub async fn scan_cleanup_candidates(
    state: State<'_, AppState>,
) -> NexusResult<CleanupScanResult> {
    let _ = state;
    Err(NexusError::not_implemented(
        "software::scan_cleanup_candidates",
    ))
}

#[tauri::command]
pub async fn plan_cleanup(
    state: State<'_, AppState>,
    candidate_ids: Vec<String>,
) -> NexusResult<CleanupPlan> {
    let _ = (state, candidate_ids);
    Err(NexusError::not_implemented("software::plan_cleanup"))
}

#[tauri::command]
pub async fn execute_cleanup(
    state: State<'_, AppState>,
    plan_hash: String,
    candidate_ids: Vec<String>,
) -> NexusResult<CleanupExecutionResult> {
    let _ = (state, plan_hash, candidate_ids);
    Err(NexusError::not_implemented("software::execute_cleanup"))
}
