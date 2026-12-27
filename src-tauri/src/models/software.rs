use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::models::system::DiskUsageInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SoftwareSource {
    Pacman,
    Aur,
    Apt,
    Dnf,
    Zypper,
    Flatpak,
    Snap,
    Appimage,
    Steam,
    Desktop,
    Nix,
    LocalBinary,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SoftwareCategory {
    Development,
    Internet,
    Media,
    Graphics,
    Office,
    Gaming,
    System,
    Utilities,
    Science,
    Communication,
    Security,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RiskLevel {
    Safe,
    Caution,
    Danger,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoragePathKind {
    Install,
    Config,
    Data,
    Cache,
    Log,
    Installer,
    Trash,
    Runtime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoragePathItem {
    pub path: String,
    pub kind: StoragePathKind,
    pub size_bytes: u64,
    pub exists: bool,
    pub is_writable: bool,
    pub is_safe_to_clean: bool,
    pub description: String,
}

// --- Unified Software Library (Module 2) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareInstallInstance {
    pub source: SoftwareSource,
    pub package_id: String,
    pub version: String,
    pub arch: Option<String>,
    pub install_path: Option<String>,
    pub desktop_file_path: Option<String>,
    pub binary_path: Option<String>,
    pub install_size_bytes: u64,
    pub user_data_bytes: u64,
    pub cache_bytes: u64,
    pub installed_at_epoch: Option<i64>,
    pub origin_repo: Option<String>,
    pub is_primary: bool,
    pub can_launch: bool,
    pub can_uninstall: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareApp {
    pub canonical_id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub icon_name: Option<String>,
    pub icon_path: Option<String>,
    pub categories: Vec<SoftwareCategory>,
    pub primary_source: SoftwareSource,
    pub sources: Vec<SoftwareSource>,
    pub instances: Vec<SoftwareInstallInstance>,
    pub version: String,
    pub total_footprint_bytes: u64,
    pub install_size_bytes: u64,
    pub user_data_bytes: u64,
    pub cache_bytes: u64,
    pub desktop_file_path: Option<String>,
    pub exec_command: Option<String>,
    pub last_launched_epoch: Option<i64>,
    pub launch_count: u64,
    pub is_essential: bool,
    pub is_system_component: bool,
    pub update_available: bool,
    pub available_version: Option<String>,
    pub deduplication_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareLibrarySnapshot {
    pub generated_at_ms: i64,
    pub total_apps: usize,
    pub total_instances: usize,
    pub duplicates_merged: usize,
    pub total_footprint_bytes: u64,
    pub by_source_counts: HashMap<String, usize>,
    pub apps: Vec<SoftwareApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStorageBreakdown {
    pub canonical_id: String,
    pub install_bytes: u64,
    pub config_bytes: u64,
    pub data_bytes: u64,
    pub cache_bytes: u64,
    pub log_bytes: u64,
    pub shared_runtime_bytes: u64,
    pub paths: Vec<StoragePathItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareAppDetail {
    pub app: SoftwareApp,
    pub storage_breakdown: AppStorageBreakdown,
    pub related_packages: Vec<String>,
    pub reverse_dependencies: Vec<String>,
    pub desktop_entries: Vec<String>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareLaunchResult {
    pub canonical_id: String,
    pub launched_source: SoftwareSource,
    pub pid: Option<u32>,
    pub command_used: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPlan {
    pub plan_hash: String,
    pub canonical_id: String,
    pub target_source: SoftwareSource,
    pub package_id: String,
    pub command_preview: Vec<String>,
    pub requires_elevation: bool,
    pub affected_packages: Vec<String>,
    pub reverse_dependencies: Vec<String>,
    pub estimated_reclaim_bytes: u64,
    pub optional_user_data_paths: Vec<StoragePathItem>,
    pub is_essential: bool,
    pub risk_level: RiskLevel,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallRequest {
    pub canonical_id: String,
    pub source: SoftwareSource,
    pub package_id: String,
    pub remove_user_data: bool,
    pub remove_orphans: bool,
    pub plan_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub success: bool,
    pub canonical_id: String,
    pub source: SoftwareSource,
    pub package_id: String,
    pub reclaimed_bytes: u64,
    pub removed_data_paths: Vec<String>,
    pub output_summary: String,
    pub duration_ms: u64,
}

// --- Downloaded Installers (Module 3) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallerKind {
    Appimage,
    Deb,
    Rpm,
    PkgTarZst,
    Flatpakref,
    Flatpakbundle,
    Tarball,
    Script,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedInstaller {
    pub id: String,
    pub file_name: String,
    pub file_path: String,
    pub kind: InstallerKind,
    pub size_bytes: u64,
    pub modified_at_epoch: i64,
    pub sha256: Option<String>,
    pub is_executable: bool,
    pub is_integrated: bool,
    pub detected_app_name: Option<String>,
    pub detected_version: Option<String>,
    pub matches_installed_app_id: Option<String>,
    pub scan_dir: String,
    pub security_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerScanResult {
    pub scanned_dirs: Vec<String>,
    pub total_count: usize,
    pub total_size_bytes: u64,
    pub installers: Vec<DownloadedInstaller>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallerActionKind {
    IntegrateAppImage,
    InstallPackage,
    OpenFolder,
    TrashFile,
    VerifyChecksum,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerActionPlan {
    pub plan_hash: String,
    pub installer_id: String,
    pub action: InstallerActionKind,
    pub command_preview: Vec<String>,
    pub requires_elevation: bool,
    pub risk_level: RiskLevel,
    pub warnings: Vec<String>,
    pub destination_path: Option<String>,
}

// --- System Packages & Package Center (Modules 4 & 5) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageManagerKind {
    Pacman,
    Paru,
    Yay,
    Apt,
    Dnf,
    Zypper,
    Flatpak,
    Snap,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageManagerStatus {
    pub kind: PackageManagerKind,
    pub available: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub is_primary: bool,
    pub supports_search: bool,
    pub supports_updates: bool,
    pub supports_orphans: bool,
    pub supports_cache_clean: bool,
    pub installed_count: Option<usize>,
    pub pending_updates_count: Option<usize>,
    pub cache_size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallReason {
    Explicit,
    Dependency,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPackage {
    pub name: String,
    pub version: String,
    pub available_version: Option<String>,
    pub source: SoftwareSource,
    pub repository: Option<String>,
    pub description: String,
    pub architecture: Option<String>,
    pub installed_size_bytes: u64,
    pub download_size_bytes: Option<u64>,
    pub install_date_epoch: Option<i64>,
    pub reason: InstallReason,
    pub is_orphan: bool,
    pub is_essential: bool,
    pub is_pinned: bool,
    pub groups: Vec<String>,
    pub licenses: Vec<String>,
    pub depends_on: Vec<String>,
    pub required_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSearchQuery {
    pub query: String,
    pub sources: Vec<SoftwareSource>,
    pub installed_only: bool,
    pub updates_only: bool,
    pub orphans_only: bool,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSearchResult {
    pub total_count: usize,
    pub items: Vec<SystemPackage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageUpdateItem {
    pub name: String,
    pub source: SoftwareSource,
    pub repository: Option<String>,
    pub current_version: String,
    pub new_version: String,
    pub download_size_bytes: Option<u64>,
    pub delta_size_bytes: Option<i64>,
    pub is_security: bool,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSummary {
    pub checked_at_ms: i64,
    pub total_updates: usize,
    pub security_updates: usize,
    pub total_download_bytes: u64,
    pub items: Vec<PackageUpdateItem>,
    pub manager_statuses: Vec<PackageManagerStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageOperationKind {
    Install,
    Remove,
    Upgrade,
    UpgradeAll,
    SyncMetadata,
    RemoveOrphans,
    CleanCache,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageOperationPlan {
    pub plan_hash: String,
    pub operation_id: String,
    pub kind: PackageOperationKind,
    pub source: SoftwareSource,
    pub packages: Vec<String>,
    pub command_preview: Vec<String>,
    pub requires_elevation: bool,
    pub affected_packages: Vec<String>,
    pub warnings: Vec<String>,
    pub risk_level: RiskLevel,
    pub is_blocked: bool,
    pub block_reason: Option<String>,
    pub estimated_download_bytes: Option<u64>,
    pub estimated_disk_delta_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageOperationRequest {
    pub kind: PackageOperationKind,
    pub source: SoftwareSource,
    pub packages: Vec<String>,
    pub plan_hash: String,
    pub remove_unused_deps: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageOperationProgressEvent {
    pub operation_id: String,
    pub stage: String,
    pub percent: Option<f64>,
    pub line: String,
    pub is_stderr: bool,
    pub finished: bool,
    pub success: Option<bool>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageOperationResult {
    pub operation_id: String,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub stdout_summary: String,
    pub stderr_summary: String,
    pub affected_packages: Vec<String>,
}

// --- Storage Accounting & Cleanup (Module 6) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageCategoryKind {
    SystemPackages,
    FlatpakApps,
    FlatpakRuntimes,
    SnapPackages,
    AppImages,
    PackageCaches,
    UserCaches,
    AppConfigData,
    SystemLogs,
    Trash,
    DownloadedInstallers,
    OrphanPackages,
    TempFiles,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CleanupSafety {
    Safe,
    Review,
    Caution,
    Protected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCategoryBreakdown {
    pub kind: StorageCategoryKind,
    pub label: String,
    pub description: String,
    pub total_bytes: u64,
    pub reclaimable_bytes: u64,
    pub item_count: usize,
    pub safety: CleanupSafety,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStorageSummary {
    pub canonical_id: String,
    pub name: String,
    pub primary_source: SoftwareSource,
    pub binary_size_bytes: u64,
    pub data_size_bytes: u64,
    pub cache_size_bytes: u64,
    pub runtime_shared_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    pub generated_at_ms: i64,
    pub mounts: Vec<DiskUsageInfo>,
    pub categories: Vec<StorageCategoryBreakdown>,
    pub total_accounted_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub top_consumers: Vec<AppStorageSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupCandidate {
    pub id: String,
    pub category: StorageCategoryKind,
    pub title: String,
    pub description: String,
    pub path_or_target: String,
    pub size_bytes: u64,
    pub safety: CleanupSafety,
    pub requires_elevation: bool,
    pub command_preview: Vec<String>,
    pub last_modified_epoch: Option<i64>,
    pub item_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupScanResult {
    pub scanned_at_ms: i64,
    pub total_reclaimable_bytes: u64,
    pub safe_reclaimable_bytes: u64,
    pub candidates: Vec<CleanupCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPlan {
    pub plan_hash: String,
    pub candidate_ids: Vec<String>,
    pub total_reclaim_bytes: u64,
    pub requires_elevation: bool,
    pub commands_preview: Vec<Vec<String>>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupFailure {
    pub candidate_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupExecutionResult {
    pub success: bool,
    pub reclaimed_bytes: u64,
    pub items_cleaned: usize,
    pub failed_items: Vec<CleanupFailure>,
    pub duration_ms: u64,
}
