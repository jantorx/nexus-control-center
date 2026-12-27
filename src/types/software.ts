// Exact 1:1 TypeScript mirrors of src-tauri/src/models/software.rs

import type { DiskUsageInfo } from "./system";

export type SoftwareSource =
  | "pacman"
  | "aur"
  | "apt"
  | "dnf"
  | "zypper"
  | "flatpak"
  | "snap"
  | "appimage"
  | "steam"
  | "desktop"
  | "nix"
  | "localBinary"
  | "custom";

export type SoftwareCategory =
  | "development"
  | "internet"
  | "media"
  | "graphics"
  | "office"
  | "gaming"
  | "system"
  | "utilities"
  | "science"
  | "communication"
  | "security"
  | "other";

export type RiskLevel = "safe" | "caution" | "danger" | "blocked";

export type StoragePathKind =
  | "install"
  | "config"
  | "data"
  | "cache"
  | "log"
  | "installer"
  | "trash"
  | "runtime";

export interface StoragePathItem {
  path: string;
  kind: StoragePathKind;
  sizeBytes: number;
  exists: boolean;
  isWritable: boolean;
  isSafeToClean: boolean;
  description: string;
}

// --- Unified Software Library (Module 2) ---

export interface SoftwareInstallInstance {
  source: SoftwareSource;
  packageId: string;
  version: string;
  arch: string | null;
  installPath: string | null;
  desktopFilePath: string | null;
  binaryPath: string | null;
  installSizeBytes: number;
  userDataBytes: number;
  cacheBytes: number;
  installedAtEpoch: number | null;
  originRepo: string | null;
  isPrimary: boolean;
  canLaunch: boolean;
  canUninstall: boolean;
}

export interface SoftwareApp {
  canonicalId: string;
  name: string;
  genericName: string | null;
  summary: string | null;
  description: string | null;
  developer: string | null;
  homepage: string | null;
  license: string | null;
  iconName: string | null;
  iconPath: string | null;
  categories: SoftwareCategory[];
  primarySource: SoftwareSource;
  sources: SoftwareSource[];
  instances: SoftwareInstallInstance[];
  version: string;
  totalFootprintBytes: number;
  installSizeBytes: number;
  userDataBytes: number;
  cacheBytes: number;
  desktopFilePath: string | null;
  execCommand: string | null;
  lastLaunchedEpoch: number | null;
  launchCount: number;
  isEssential: boolean;
  isSystemComponent: boolean;
  updateAvailable: boolean;
  availableVersion: string | null;
  deduplicationReason: string | null;
}

export interface SoftwareLibrarySnapshot {
  generatedAtMs: number;
  totalApps: number;
  totalInstances: number;
  duplicatesMerged: number;
  totalFootprintBytes: number;
  bySourceCounts: Record<string, number>;
  apps: SoftwareApp[];
}

export interface AppStorageBreakdown {
  canonicalId: string;
  installBytes: number;
  configBytes: number;
  dataBytes: number;
  cacheBytes: number;
  logBytes: number;
  sharedRuntimeBytes: number;
  paths: StoragePathItem[];
}

export interface SoftwareAppDetail {
  app: SoftwareApp;
  storageBreakdown: AppStorageBreakdown;
  relatedPackages: string[];
  reverseDependencies: string[];
  desktopEntries: string[];
  permissions: string[];
}

export interface SoftwareLaunchResult {
  canonicalId: string;
  launchedSource: SoftwareSource;
  pid: number | null;
  commandUsed: string[];
}

export interface UninstallPlan {
  planHash: string;
  canonicalId: string;
  targetSource: SoftwareSource;
  packageId: string;
  commandPreview: string[];
  requiresElevation: boolean;
  affectedPackages: string[];
  reverseDependencies: string[];
  estimatedReclaimBytes: number;
  optionalUserDataPaths: StoragePathItem[];
  isEssential: boolean;
  riskLevel: RiskLevel;
  warnings: string[];
}

export interface UninstallRequest {
  canonicalId: string;
  source: SoftwareSource;
  packageId: string;
  removeUserData: boolean;
  removeOrphans: boolean;
  planHash: string;
}

export interface UninstallResult {
  success: boolean;
  canonicalId: string;
  source: SoftwareSource;
  packageId: string;
  reclaimedBytes: number;
  removedDataPaths: string[];
  outputSummary: string;
  durationMs: number;
}

// --- Downloaded Installers (Module 3) ---

export type InstallerKind =
  | "appimage"
  | "deb"
  | "rpm"
  | "pkgTarZst"
  | "flatpakref"
  | "flatpakbundle"
  | "tarball"
  | "script"
  | "other";

export interface DownloadedInstaller {
  id: string;
  fileName: string;
  filePath: string;
  kind: InstallerKind;
  sizeBytes: number;
  modifiedAtEpoch: number;
  sha256: string | null;
  isExecutable: boolean;
  isIntegrated: boolean;
  detectedAppName: string | null;
  detectedVersion: string | null;
  matchesInstalledAppId: string | null;
  scanDir: string;
  securityNotes: string[];
}

export interface InstallerScanResult {
  scannedDirs: string[];
  totalCount: number;
  totalSizeBytes: number;
  installers: DownloadedInstaller[];
}

export type InstallerActionKind =
  | "integrateAppImage"
  | "installPackage"
  | "openFolder"
  | "trashFile"
  | "verifyChecksum";

export interface InstallerActionPlan {
  planHash: string;
  installerId: string;
  action: InstallerActionKind;
  commandPreview: string[];
  requiresElevation: boolean;
  riskLevel: RiskLevel;
  warnings: string[];
  destinationPath: string | null;
}

// --- System Packages & Package Center (Modules 4 & 5) ---

export type PackageManagerKind =
  | "pacman"
  | "paru"
  | "yay"
  | "apt"
  | "dnf"
  | "zypper"
  | "flatpak"
  | "snap";

export interface PackageManagerStatus {
  kind: PackageManagerKind;
  available: boolean;
  binaryPath: string | null;
  version: string | null;
  isPrimary: boolean;
  supportsSearch: boolean;
  supportsUpdates: boolean;
  supportsOrphans: boolean;
  supportsCacheClean: boolean;
  installedCount: number | null;
  pendingUpdatesCount: number | null;
  cacheSizeBytes: number | null;
}

export type InstallReason = "explicit" | "dependency" | "unknown";

export interface SystemPackage {
  name: string;
  version: string;
  availableVersion: string | null;
  source: SoftwareSource;
  repository: string | null;
  description: string;
  architecture: string | null;
  installedSizeBytes: number;
  downloadSizeBytes: number | null;
  installDateEpoch: number | null;
  reason: InstallReason;
  isOrphan: boolean;
  isEssential: boolean;
  isPinned: boolean;
  groups: string[];
  licenses: string[];
  dependsOn: string[];
  requiredBy: string[];
}

export interface PackageSearchQuery {
  query: string;
  sources: SoftwareSource[];
  installedOnly: boolean;
  updatesOnly: boolean;
  orphansOnly: boolean;
  limit: number | null;
  offset: number | null;
}

export interface PackageSearchResult {
  totalCount: number;
  items: SystemPackage[];
}

export interface PackageUpdateItem {
  name: string;
  source: SoftwareSource;
  repository: string | null;
  currentVersion: string;
  newVersion: string;
  downloadSizeBytes: number | null;
  deltaSizeBytes: number | null;
  isSecurity: boolean;
  summary: string | null;
}

export interface UpdateSummary {
  checkedAtMs: number;
  totalUpdates: number;
  securityUpdates: number;
  totalDownloadBytes: number;
  items: PackageUpdateItem[];
  managerStatuses: PackageManagerStatus[];
}

export type PackageOperationKind =
  | "install"
  | "remove"
  | "upgrade"
  | "upgradeAll"
  | "syncMetadata"
  | "removeOrphans"
  | "cleanCache";

export interface PackageOperationPlan {
  planHash: string;
  operationId: string;
  kind: PackageOperationKind;
  source: SoftwareSource;
  packages: string[];
  commandPreview: string[];
  requiresElevation: boolean;
  affectedPackages: string[];
  warnings: string[];
  riskLevel: RiskLevel;
  isBlocked: boolean;
  blockReason: string | null;
  estimatedDownloadBytes: number | null;
  estimatedDiskDeltaBytes: number | null;
}

export interface PackageOperationRequest {
  kind: PackageOperationKind;
  source: SoftwareSource;
  packages: string[];
  planHash: string;
  removeUnusedDeps: boolean;
}

export interface PackageOperationProgressEvent {
  operationId: string;
  stage: string;
  percent: number | null;
  line: string;
  isStderr: boolean;
  finished: boolean;
  success: boolean | null;
  errorMessage: string | null;
}

export interface PackageOperationResult {
  operationId: string;
  success: boolean;
  exitCode: number | null;
  durationMs: number;
  stdoutSummary: string;
  stderrSummary: string;
  affectedPackages: string[];
}

// --- Storage Accounting & Cleanup (Module 6) ---

export type StorageCategoryKind =
  | "systemPackages"
  | "flatpakApps"
  | "flatpakRuntimes"
  | "snapPackages"
  | "appImages"
  | "packageCaches"
  | "userCaches"
  | "appConfigData"
  | "systemLogs"
  | "trash"
  | "downloadedInstallers"
  | "orphanPackages"
  | "tempFiles"
  | "other";

export type CleanupSafety = "safe" | "review" | "caution" | "protected";

export interface StorageCategoryBreakdown {
  kind: StorageCategoryKind;
  label: string;
  description: string;
  totalBytes: number;
  reclaimableBytes: number;
  itemCount: number;
  safety: CleanupSafety;
  paths: string[];
}

export interface AppStorageSummary {
  canonicalId: string;
  name: string;
  primarySource: SoftwareSource;
  binarySizeBytes: number;
  dataSizeBytes: number;
  cacheSizeBytes: number;
  runtimeSharedBytes: number;
  totalBytes: number;
}

export interface StorageOverview {
  generatedAtMs: number;
  mounts: DiskUsageInfo[];
  categories: StorageCategoryBreakdown[];
  totalAccountedBytes: number;
  totalReclaimableBytes: number;
  topConsumers: AppStorageSummary[];
}

export interface CleanupCandidate {
  id: string;
  category: StorageCategoryKind;
  title: string;
  description: string;
  pathOrTarget: string;
  sizeBytes: number;
  safety: CleanupSafety;
  requiresElevation: boolean;
  commandPreview: string[];
  lastModifiedEpoch: number | null;
  itemCount: number | null;
}

export interface CleanupScanResult {
  scannedAtMs: number;
  totalReclaimableBytes: number;
  safeReclaimableBytes: number;
  candidates: CleanupCandidate[];
}

export interface CleanupPlan {
  planHash: string;
  candidateIds: string[];
  totalReclaimBytes: number;
  requiresElevation: boolean;
  commandsPreview: string[][];
  warnings: string[];
}

export interface CleanupFailure {
  candidateId: string;
  reason: string;
}

export interface CleanupExecutionResult {
  success: boolean;
  reclaimedBytes: number;
  itemsCleaned: number;
  failedItems: CleanupFailure[];
  durationMs: number;
}
