import type {
  InstallerKind,
  SoftwareCategory,
  SoftwareSource,
  TemperatureUnit,
} from "@/types";

const IEC_UNITS = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"] as const;
const SI_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"] as const;

export function formatBytes(
  bytes: number | null | undefined,
  standard: "iec" | "si" = "iec",
): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return "—";
  }
  const abs = Math.abs(bytes);
  const sign = bytes < 0 ? "-" : "";
  if (abs === 0) return "0 B";

  const base = standard === "iec" ? 1024 : 1000;
  const units = standard === "iec" ? IEC_UNITS : SI_UNITS;
  const exp = Math.min(
    Math.floor(Math.log(abs) / Math.log(base)),
    units.length - 1,
  );
  const value = abs / Math.pow(base, exp);
  const unit = units[exp] ?? "B";

  if (exp === 0) {
    return `${sign}${Math.round(value)} ${unit}`;
  }
  const decimals = value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${sign}${value.toFixed(decimals)} ${unit}`;
}

export function formatBytesSigned(
  bytes: number | null | undefined,
  standard: "iec" | "si" = "iec",
): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return "—";
  }
  if (bytes === 0) return "0 B";
  const prefix = bytes > 0 ? "+" : "";
  return `${prefix}${formatBytes(bytes, standard)}`;
}

export function formatRate(bytesPerSec: number | null | undefined): string {
  if (
    bytesPerSec === null ||
    bytesPerSec === undefined ||
    !Number.isFinite(bytesPerSec)
  ) {
    return "—";
  }
  if (bytesPerSec <= 0) return "0 B/s";
  return `${formatBytes(bytesPerSec, "si")}/s`;
}

export function formatPercent(
  value: number | null | undefined,
  decimals = 1,
): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "—";
  }
  return `${value.toFixed(decimals)}%`;
}

export function formatTemperature(
  celsius: number | null | undefined,
  unit: TemperatureUnit = "celsius",
): string {
  if (celsius === null || celsius === undefined || !Number.isFinite(celsius)) {
    return "—";
  }
  if (unit === "fahrenheit") {
    const f = (celsius * 9) / 5 + 32;
    return `${f.toFixed(1)}°F`;
  }
  return `${celsius.toFixed(1)}°C`;
}

export function formatFrequency(mhz: number | null | undefined): string {
  if (mhz === null || mhz === undefined || !Number.isFinite(mhz) || mhz <= 0) {
    return "—";
  }
  if (mhz >= 1000) {
    return `${(mhz / 1000).toFixed(2)} GHz`;
  }
  return `${Math.round(mhz)} MHz`;
}

export function formatUptime(seconds: number | null | undefined): string {
  if (
    seconds === null ||
    seconds === undefined ||
    !Number.isFinite(seconds) ||
    seconds < 0
  ) {
    return "—";
  }
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;

  if (days > 0) return `${days}d ${hours}h ${minutes}m`;
  if (hours > 0) return `${hours}h ${minutes}m`;
  if (minutes > 0) return `${minutes}m ${secs}s`;
  return `${secs}s`;
}

export function formatDurationMs(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) {
    return "—";
  }
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  const mins = Math.floor(ms / 60_000);
  const secs = Math.round((ms % 60_000) / 1000);
  return `${mins}m ${secs}s`;
}

export function formatEpochRelative(
  epochSecs: number | null | undefined,
  nowMs = Date.now(),
): string {
  if (
    epochSecs === null ||
    epochSecs === undefined ||
    !Number.isFinite(epochSecs) ||
    epochSecs <= 0
  ) {
    return "—";
  }
  const diffSecs = Math.max(0, Math.floor(nowMs / 1000 - epochSecs));
  if (diffSecs < 60) return "just now";
  if (diffSecs < 3600) return `${Math.floor(diffSecs / 60)}m ago`;
  if (diffSecs < 86_400) return `${Math.floor(diffSecs / 3600)}h ago`;
  const days = Math.floor(diffSecs / 86_400);
  if (days < 30) return `${days}d ago`;
  if (days < 365) return `${Math.floor(days / 30)}mo ago`;
  return `${Math.floor(days / 365)}y ago`;
}

export function formatEpochDate(epochSecs: number | null | undefined): string {
  if (
    epochSecs === null ||
    epochSecs === undefined ||
    !Number.isFinite(epochSecs) ||
    epochSecs <= 0
  ) {
    return "—";
  }
  const d = new Date(epochSecs * 1000);
  return d.toISOString().slice(0, 10);
}

export function formatTimestamp(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms <= 0) {
    return "—";
  }
  const d = new Date(ms);
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mi = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd} ${hh}:${mi}:${ss}`;
}

export function formatTimeShort(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms <= 0) {
    return "—";
  }
  const d = new Date(ms);
  const hh = String(d.getHours()).padStart(2, "0");
  const mi = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${mi}:${ss}`;
}

export function formatCommandArgv(argv: string[]): string {
  return argv
    .map((part) => {
      if (part === "") return "''";
      if (/^[a-zA-Z0-9_./:=+-]+$/.test(part)) return part;
      return `'${part.replace(/'/g, "'\\''")}'`;
    })
    .join(" ");
}

const SOURCE_LABELS: Record<SoftwareSource, string> = {
  pacman: "Pacman",
  aur: "AUR",
  apt: "APT",
  dnf: "DNF",
  zypper: "Zypper",
  flatpak: "Flatpak",
  snap: "Snap",
  appimage: "AppImage",
  steam: "Steam",
  desktop: "Desktop",
  nix: "Nix",
  localBinary: "Manual",
  custom: "Custom",
};

export function formatSourceLabel(source: SoftwareSource): string {
  return SOURCE_LABELS[source] ?? source;
}

const CATEGORY_LABELS: Record<SoftwareCategory, string> = {
  development: "Development",
  internet: "Internet",
  media: "Media",
  graphics: "Graphics",
  office: "Office",
  gaming: "Gaming",
  system: "System",
  utilities: "Utilities",
  science: "Science",
  communication: "Communication",
  security: "Security",
  other: "Other",
};

export function formatCategoryLabel(category: SoftwareCategory): string {
  return CATEGORY_LABELS[category] ?? category;
}

const INSTALLER_LABELS: Record<InstallerKind, string> = {
  appimage: ".AppImage",
  deb: ".deb",
  rpm: ".rpm",
  pkgTarZst: ".pkg.tar.zst",
  flatpakref: ".flatpakref",
  flatpakbundle: ".flatpak",
  tarball: "Archive",
  script: "Script",
  other: "Other",
};

export function formatInstallerKind(kind: InstallerKind): string {
  return INSTALLER_LABELS[kind] ?? kind;
}

export function getMonogram(name: string): string {
  const cleaned = name.trim();
  if (!cleaned) return "?";
  const words = cleaned.split(/[\s._-]+/).filter(Boolean);
  if (words.length >= 2) {
    return `${words[0]?.[0] ?? ""}${words[1]?.[0] ?? ""}`.toUpperCase();
  }
  return cleaned.slice(0, 2).toUpperCase();
}
