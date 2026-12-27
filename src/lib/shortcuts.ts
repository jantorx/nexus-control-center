export interface ShortcutDescriptor {
  keys: string;
  scope: "Global" | "Active View" | "Tables";
  description: string;
}

export const KEYBOARD_SHORTCUTS: ShortcutDescriptor[] = [
  { keys: "Ctrl + K", scope: "Global", description: "Open or close Command Palette" },
  { keys: "Ctrl + B", scope: "Global", description: "Toggle sidebar expanded or collapsed" },
  { keys: "Ctrl + ,", scope: "Global", description: "Open Settings" },
  { keys: "Ctrl + `", scope: "Global", description: "Jump to Integrated Terminal" },
  { keys: "Alt + 1 … 9", scope: "Global", description: "Jump directly to primary views" },
  { keys: "Ctrl + F", scope: "Active View", description: "Focus in-view search or filter input" },
  { keys: "Ctrl + R", scope: "Active View", description: "Refresh current view data" },
  { keys: "↑ / ↓ & Enter", scope: "Tables", description: "Select table rows and open Detail Drawer" },
  { keys: "Esc", scope: "Global", description: "Close active modal, palette, menu, or drawer" },
];

export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  if (target.isContentEditable) return true;
  if (target.closest(".xterm")) return true;
  return false;
}
