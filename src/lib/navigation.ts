import type { AccentColor } from "@/types";

export type ModuleId =
  | "overview"
  | "processes"
  | "network"
  | "software"
  | "downloads"
  | "packages"
  | "storage"
  | "services"
  | "automation"
  | "terminal"
  | "assistant"
  | "settings";

export type NavGroupId = "monitor" | "software" | "system" | "tools" | "footer";

export interface NavItemDefinition {
  id: ModuleId;
  label: string;
  shortLabel: string;
  description: string;
  group: NavGroupId;
  shortcut?: string;
  altNumber?: number;
  aliases: string[];
  optional?: boolean;
}

export const NAV_GROUPS: Array<{ id: NavGroupId; label: string }> = [
  { id: "monitor", label: "Monitor" },
  { id: "software", label: "Software & Storage" },
  { id: "system", label: "System & Admin" },
  { id: "tools", label: "Tools" },
];

export const NAV_ITEMS: NavItemDefinition[] = [
  {
    id: "overview",
    label: "Overview & Monitor",
    shortLabel: "Overview",
    description: "Real-time CPU, memory, GPU, disk, network, and host telemetry",
    group: "monitor",
    shortcut: "Alt+1",
    altNumber: 1,
    aliases: ["dashboard", "telemetry", "cpu", "ram", "gpu", "hardware", "monitor"],
  },
  {
    id: "processes",
    label: "Processes",
    shortLabel: "Processes",
    description: "Inspect running processes, process tree, signals, and priority",
    group: "monitor",
    shortcut: "Alt+2",
    altNumber: 2,
    aliases: ["task manager", "pids", "kill", "renice", "htop", "ps"],
  },
  {
    id: "network",
    label: "Network",
    shortLabel: "Network",
    description: "Interfaces, throughput, active sockets, and safe diagnostics",
    group: "monitor",
    shortcut: "Alt+3",
    altNumber: 3,
    aliases: ["wifi", "ethernet", "ports", "sockets", "ping", "dns", "ip"],
  },
  {
    id: "software",
    label: "Software Library",
    shortLabel: "Software Library",
    description: "Unified applications across Pacman, APT, DNF, Flatpak, Snap, and AppImage",
    group: "software",
    shortcut: "Alt+4",
    altNumber: 4,
    aliases: ["apps", "applications", "uninstall", "flatpak", "snap", "appimage"],
  },
  {
    id: "downloads",
    label: "Downloaded Installers",
    shortLabel: "Installers",
    description: "Detected .deb, .rpm, .AppImage, .flatpak, and .pkg.tar.zst files",
    group: "software",
    shortcut: "Alt+5",
    altNumber: 5,
    aliases: ["downloads", "deb", "rpm", "appimage", "flatpakref", "installer"],
  },
  {
    id: "packages",
    label: "Packages & Updates",
    shortLabel: "Packages & Updates",
    description: "Installed system packages, repository search, and available updates",
    group: "software",
    shortcut: "Alt+6",
    altNumber: 6,
    aliases: [
      "package center",
      "system packages",
      "updates",
      "upgrade",
      "pacman",
      "apt",
      "dnf",
      "orphans",
    ],
  },
  {
    id: "storage",
    label: "Storage & Cleanup",
    shortLabel: "Storage & Cleanup",
    description: "Mounted partitions, honest storage accounting, and safe cache cleanup",
    group: "software",
    shortcut: "Alt+7",
    altNumber: 7,
    aliases: ["disk", "space", "cleanup", "cache", "trash", "journal", "partitions"],
  },
  {
    id: "services",
    label: "Services",
    shortLabel: "Services",
    description: "Systemd system and user units, startup state, and live journal logs",
    group: "system",
    shortcut: "Alt+8",
    altNumber: 8,
    aliases: ["systemd", "daemons", "units", "journalctl", "systemctl"],
  },
  {
    id: "automation",
    label: "Automation",
    shortLabel: "Automation",
    description: "Reusable maintenance tasks, schedules, and run history",
    group: "system",
    shortcut: "Alt+9",
    altNumber: 9,
    aliases: ["scripts", "tasks", "cron", "schedules", "jobs"],
  },
  {
    id: "terminal",
    label: "Terminal",
    shortLabel: "Terminal",
    description: "Multi-tab integrated PTY terminal synchronized with NEXUS theme",
    group: "tools",
    shortcut: "Ctrl+`",
    aliases: ["shell", "bash", "zsh", "pty", "console", "cli"],
  },
  {
    id: "assistant",
    label: "AI Assistant",
    shortLabel: "AI Assistant",
    description: "Optional local-first diagnostic assistant (never auto-executes commands)",
    group: "tools",
    aliases: ["ai", "ollama", "llm", "help", "diagnostics"],
    optional: true,
  },
  {
    id: "settings",
    label: "Settings",
    shortLabel: "Settings",
    description: "Appearance, accents, monitoring intervals, safety, audit log, and AI config",
    group: "footer",
    shortcut: "Ctrl+,",
    aliases: ["preferences", "theme", "accent", "audit", "shortcuts", "config"],
  },
];

export const NAV_BY_ID: Record<ModuleId, NavItemDefinition> = NAV_ITEMS.reduce(
  (acc, item) => {
    acc[item.id] = item;
    return acc;
  },
  {} as Record<ModuleId, NavItemDefinition>,
);

export function isModuleId(value: string): value is ModuleId {
  return value in NAV_BY_ID;
}

export interface AccentPresetMeta {
  id: AccentColor;
  label: string;
  swatchDark: string;
  swatchLight: string;
}

export const ACCENT_PRESETS: AccentPresetMeta[] = [
  { id: "cobalt", label: "Cobalt", swatchDark: "#2563EB", swatchLight: "#2563EB" },
  { id: "emerald", label: "Emerald", swatchDark: "#10B981", swatchLight: "#047857" },
  { id: "amber", label: "Amber", swatchDark: "#F59E0B", swatchLight: "#B45309" },
  { id: "violet", label: "Violet", swatchDark: "#7C3AED", swatchLight: "#6D28D9" },
  { id: "rose", label: "Rose", swatchDark: "#E11D48", swatchLight: "#BE123C" },
  { id: "slate", label: "Slate", swatchDark: "#E2E8F0", swatchLight: "#334155" },
];
