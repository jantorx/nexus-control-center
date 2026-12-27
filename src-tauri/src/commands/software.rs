use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::error::{NexusError, NexusResult};
use crate::models::{
    CleanupExecutionResult, CleanupPlan, CleanupScanResult, InstallerActionKind,
    InstallerActionPlan, InstallerScanResult, PackageManagerStatus, PackageOperationKind,
    PackageOperationPlan, PackageOperationProgressEvent, PackageOperationRequest,
    PackageOperationResult, PackageSearchQuery, PackageSearchResult, SoftwareAppDetail,
    SoftwareLaunchResult, SoftwareLibrarySnapshot, SoftwareSource, StorageOverview, UninstallPlan,
    UninstallRequest, UninstallResult, UpdateSummary,
};
use crate::software::{self, ProgressCallback};
use crate::state::AppState;

const PKG_PROGRESS_EVENT: &str = "nexus://pkg-progress";

fn make_progress_callback(app: AppHandle) -> ProgressCallback {
    Arc::new(move |event: PackageOperationProgressEvent| {
        let _ = app.emit(PKG_PROGRESS_EVENT, event);
    })
}

// --- Unified Software Library (Module 2) ---

#[tauri::command]
pub async fn get_software_library(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> NexusResult<SoftwareLibrarySnapshot> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::library::get_software_library(&inner, force_refresh))
        .await
        .map_err(|e| NexusError::internal(format!("get_software_library task failed: {e}")))?
}

#[tauri::command]
pub async fn get_software_detail(
    state: State<'_, AppState>,
    canonical_id: String,
) -> NexusResult<SoftwareAppDetail> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::library::get_software_detail(&inner, &canonical_id))
        .await
        .map_err(|e| NexusError::internal(format!("get_software_detail task failed: {e}")))?
}

#[tauri::command]
pub async fn launch_software(
    state: State<'_, AppState>,
    canonical_id: String,
    source: Option<SoftwareSource>,
) -> NexusResult<SoftwareLaunchResult> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::library::launch_software(&inner, &canonical_id, source))
        .await
        .map_err(|e| NexusError::internal(format!("launch_software task failed: {e}")))?
}

#[tauri::command]
pub async fn plan_software_uninstall(
    state: State<'_, AppState>,
    canonical_id: String,
    source: SoftwareSource,
    package_id: String,
) -> NexusResult<UninstallPlan> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        software::uninstall::plan_software_uninstall(&inner, canonical_id, source, package_id)
    })
    .await
    .map_err(|e| NexusError::internal(format!("plan_software_uninstall task failed: {e}")))?
}

#[tauri::command]
pub async fn execute_software_uninstall(
    app: AppHandle,
    state: State<'_, AppState>,
    request: UninstallRequest,
) -> NexusResult<UninstallResult> {
    let cb = make_progress_callback(app);
    software::uninstall::execute_software_uninstall(state.inner(), request, Some(cb)).await
}

// --- Downloaded Installers (Module 3) ---

#[tauri::command]
pub async fn scan_downloaded_installers(
    state: State<'_, AppState>,
    extra_dirs: Option<Vec<String>>,
) -> NexusResult<InstallerScanResult> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        software::installers::scan_downloaded_installers(&inner, extra_dirs)
    })
    .await
    .map_err(|e| NexusError::internal(format!("scan_downloaded_installers task failed: {e}")))?
}

#[tauri::command]
pub async fn plan_installer_action(
    state: State<'_, AppState>,
    installer_id: String,
    action: InstallerActionKind,
) -> NexusResult<InstallerActionPlan> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        software::installers::plan_installer_action(&inner, installer_id, action)
    })
    .await
    .map_err(|e| NexusError::internal(format!("plan_installer_action task failed: {e}")))?
}

#[tauri::command]
pub async fn execute_installer_action(
    app: AppHandle,
    state: State<'_, AppState>,
    installer_id: String,
    action: InstallerActionKind,
    plan_hash: String,
) -> NexusResult<PackageOperationResult> {
    let cb = make_progress_callback(app);
    software::installers::execute_installer_action(
        state.inner(),
        installer_id,
        action,
        plan_hash,
        Some(cb),
    )
    .await
}

// --- System Packages & Package Center (Modules 4 & 5) ---

#[tauri::command]
pub async fn get_package_managers(
    _state: State<'_, AppState>,
) -> NexusResult<Vec<PackageManagerStatus>> {
    tokio::task::spawn_blocking(software::packages::get_package_managers)
        .await
        .map_err(|e| NexusError::internal(format!("get_package_managers task failed: {e}")))?
}

#[tauri::command]
pub async fn search_packages(
    _state: State<'_, AppState>,
    query: PackageSearchQuery,
) -> NexusResult<PackageSearchResult> {
    tokio::task::spawn_blocking(move || software::packages::search_packages(query))
        .await
        .map_err(|e| NexusError::internal(format!("search_packages task failed: {e}")))?
}

#[tauri::command]
pub async fn check_package_updates(
    _state: State<'_, AppState>,
    force_sync: Option<bool>,
) -> NexusResult<UpdateSummary> {
    tokio::task::spawn_blocking(move || software::packages::check_package_updates(force_sync))
        .await
        .map_err(|e| NexusError::internal(format!("check_package_updates task failed: {e}")))?
}

#[tauri::command]
pub async fn plan_package_operation(
    state: State<'_, AppState>,
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: Vec<String>,
) -> NexusResult<PackageOperationPlan> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        software::packages::plan_package_operation(&inner, kind, source, packages)
    })
    .await
    .map_err(|e| NexusError::internal(format!("plan_package_operation task failed: {e}")))?
}

#[tauri::command]
pub async fn execute_package_operation(
    app: AppHandle,
    state: State<'_, AppState>,
    request: PackageOperationRequest,
) -> NexusResult<PackageOperationResult> {
    let cb = make_progress_callback(app);
    software::packages::execute_package_operation(state.inner(), request, Some(cb)).await
}

// --- Storage Accounting & Cleanup (Module 6) ---

#[tauri::command]
pub async fn get_storage_overview(
    state: State<'_, AppState>,
    force_refresh: Option<bool>,
) -> NexusResult<StorageOverview> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::storage::get_storage_overview(&inner, force_refresh))
        .await
        .map_err(|e| NexusError::internal(format!("get_storage_overview task failed: {e}")))?
}

#[tauri::command]
pub async fn scan_cleanup_candidates(
    state: State<'_, AppState>,
) -> NexusResult<CleanupScanResult> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::cleanup::scan_cleanup_candidates(&inner))
        .await
        .map_err(|e| NexusError::internal(format!("scan_cleanup_candidates task failed: {e}")))?
}

#[tauri::command]
pub async fn plan_cleanup(
    state: State<'_, AppState>,
    candidate_ids: Vec<String>,
) -> NexusResult<CleanupPlan> {
    let inner = state.inner().clone();
    tokio::task::spawn_blocking(move || software::cleanup::plan_cleanup(&inner, candidate_ids))
        .await
        .map_err(|e| NexusError::internal(format!("plan_cleanup task failed: {e}")))?
}

#[tauri::command]
pub async fn execute_cleanup(
    app: AppHandle,
    state: State<'_, AppState>,
    plan_hash: String,
    candidate_ids: Vec<String>,
) -> NexusResult<CleanupExecutionResult> {
    let cb = make_progress_callback(app);
    software::cleanup::execute_cleanup(state.inner(), plan_hash, candidate_ids, Some(cb)).await
}
