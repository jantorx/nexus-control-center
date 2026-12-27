# Project NEXUS — Studio Design System Specification

> **Purpose**: Authoritative visual language, design tokens, layout geometry, interaction patterns, and component blueprints for **NEXUS — Linux Control Center** (`io.github.nexuslinux.nexus`).
> **Audience**: Frontend implementation engineers (`ui-studio`) and QA/visual verifiers. Every CSS custom property, contrast ratio, spacing step, and component state below is copy-ready and WCAG 2.1 AA+ verified.

---

## 1. Aesthetic Manifesto & Non-Negotiable Guardrails

NEXUS is designed like a **flagship commercial desktop instrument**—combining the typographic calm and structural precision of **Linear**, **Raycast**, **Apple System Settings**, **Things**, and **Craft**, tailored specifically to the information density and engineering honesty expected by Linux desktop users.

### Core Design Principles
1. **Structural Clarity Over Visual Decoration**: Depth is communicated through a disciplined 5-step neutral luminance scale and crisp `1px` hairline borders—not heavy drop shadows or frosted-glass blurs.
2. **Data Honesty First**: Every metric, byte size, CPU percentage, PID, and throughput counter renders in aligned `tabular-nums`, with honest axis scales, explicit units, and clear "Unavailable / Unsupported" states rather than fake zeros or placeholder animations.
3. **Calm Default, Surgical Emphasis**: ~92% of the viewport is composed of restrained neutral surfaces and ink. Color is reserved strictly for active navigation, primary actions, live chart series, and semantic health/risk warnings.
4. **Equal Flagship Polish in Dark & Light Modes**: Dark mode is the default, but Light mode uses calibrated neutral stone/paper surfaces with dedicated high-contrast borders and accent shades—never an inverted afterthought.
5. **Keyboard-First Speed**: Every major view, search bar, command palette (`Ctrl+K`), table selection, and confirmation flow works seamlessly via keyboard with crisp focus rings.

### Explicitly Forbidden Anti-Patterns
Implementations **MUST NOT** introduce any of the following:
- Generic "AI dashboard" aesthetics (floating purple-blue neon cards on pitch-black backgrounds).
- Excessive glassmorphism (`backdrop-filter: blur(...)` on cards, sidebars, or tables). *Exception*: subtle backdrop dimming (`rgba(0,0,0,0.55)`) behind modal dialogs only.
- Decorative multi-stop gradients on cards, headers, sidebar backgrounds, or metric tiles.
- Neon glow clutter (`box-shadow: 0 0 24px ...` glowing borders or glowing chart lines).
- Huge vanity KPI typography (`48px–64px` oversized stat numbers wasting vertical space).
- Random rainbow badge palettes (every pill a different saturated hue).
- Inconsistent border radii (mixing `rounded-none`, `rounded-md`, `rounded-2xl`, `rounded-full` arbitrarily).
- Bloated nested cards (cards inside cards inside cards). Maximum nesting depth is **1 level** (`canvas -> surface`, using hairline dividers inside surfaces rather than nested boxes).
- Overloaded top navigation bars or cluttered icon-soup toolbars.

---

## 2. Color System & Verified WCAG Contrast Tokens

All colors are defined via CSS custom properties on `:root` / `[data-theme="dark"]` and `[data-theme="light"]`, combined with `[data-accent="<name>"]`. Every foreground/background text pair and solid button pair below has been mathematically verified against **WCAG 2.1 AA (≥ 4.5:1)**, with primary and secondary text achieving **WCAG AAA (≥ 6.5:1–18.5:1)**.

### 2.1 Neutral Surface Depth Hierarchy

```
Level 0: --bg-canvas    (Main scrollable workspace backdrop)
Level 1: --bg-sidebar   (Left navigation rail, separated by 1px --border-subtle)
Level 2: --bg-surface   (Primary cards, tables, detail panels)
Level 3: --bg-elevated  (Row hover, sticky table headers, segmented controls, secondary buttons)
Level 4: --bg-popover   (Modals, Command Palette, Context Menus, Dropdowns, Tooltips)
Sunken:  --bg-inset     (Text inputs, command preview boxes, embedded code/log wells)
```

| Token | Dark Theme (Default) | Light Theme | Usage |
| :--- | :--- | :--- | :--- |
| `--bg-canvas` | `#0D0E11` | `#F7F8FA` | Window & main scroll viewport |
| `--bg-sidebar` | `#111317` | `#F0F2F5` | Collapsible navigation rail |
| `--bg-surface` | `#16181D` | `#FFFFFF` | Data cards, tables, drawers |
| `--bg-elevated` | `#1D2026` | `#F3F4F6` | Row hover, table headers, secondary controls |
| `--bg-popover` | `#22262E` | `#FFFFFF` | Modals, context menus, command palette |
| `--bg-inset` | `#0A0B0E` | `#ECEFF3` | Inputs, command/SQL/log preview wells |
| `--border-subtle` | `rgba(255, 255, 255, 0.065)` | `rgba(15, 23, 42, 0.07)` | Table row rules, sidebar divider, internal splits |
| `--border-default` | `rgba(255, 255, 255, 0.11)` | `rgba(15, 23, 42, 0.12)` | Card frames, inputs, default buttons |
| `--border-strong` | `rgba(255, 255, 255, 0.19)` | `rgba(15, 23, 42, 0.22)` | Hover/active borders, modal outlines |
| `--text-primary` | `#F1F3F5` *(15.97:1 on surface)* | `#111318` *(18.58:1 on surface)* | Headings, primary cell values, active labels |
| `--text-secondary` | `#9DA5B4` *(7.17:1 on surface)* | `#4B5563` *(7.56:1 on surface)* | Descriptions, secondary columns, inactive nav |
| `--text-tertiary` | `#868F9F` *(5.45:1 surf / 4.65:1 pop)* | `#616A78` *(5.47:1 surf / 4.87:1 side)* | Timestamps, unit suffixes, group headers, hints |
| `--text-disabled` | `#525866` | `#9CA3AF` | Disabled controls only |

### 2.2 Semantic Status Tokens

| Role | Dark Text/Icon | Dark Surface Tint | Light Text/Icon | Light Surface Tint | Verified Contrast (Text on Surface) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Success** (Running / Healthy / Verified) | `#34D399` | `rgba(52, 211, 153, 0.12)` | `#047857` | `#ECFDF5` | Dark `9.24:1` · Light `5.48:1` |
| **Warning** (Degraded / Update / Caution) | `#FBBF24` | `rgba(251, 191, 36, 0.12)` | `#B45309` | `#FFFBEB` | Dark `10.64:1` · Light `5.02:1` |
| **Danger** (Failed / Essential / Destructive) | `#F87171` | `rgba(248, 113, 113, 0.12)` | `#B91C1C` | `#FEF2F2` | Dark `6.42:1` · Light `6.47:1` |
| **Info** (Neutral Notice / Origin Tag) | `#60A5FA` | `rgba(96, 165, 250, 0.12)` | `#1D4ED8` | `#EFF6FF` | Dark `6.99:1` · Light `6.70:1` |
| **Danger Action Button** | `#DC2626` (fg `#FFFFFF`) | Hover `#B91C1C` | `#B91C1C` (fg `#FFFFFF`) | Hover `#991B1B` | Dark `4.83:1` · Light `6.47:1` |

### 2.3 Configurable Accent Color System (6 Presets)

Users can switch accents live in **Settings** (`document.documentElement.dataset.accent = "cobalt"`). Default accent is **`cobalt`**.

| Accent | Mode | `--accent-solid` | `--accent-hover` | `--accent-fg` | Btn Contrast | `--accent-text` | Text Contrast (`surface`) | `--chart-secondary` |
| :--- | :--- | :--- | :--- | :--- | :---: | :--- | :---: | :--- |
| **Cobalt** *(Default)* | Dark | `#2563EB` | `#1D4ED8` | `#FFFFFF` | `5.17:1` | `#60A5FA` | `6.99:1` | `#38BDF8` |
| | Light | `#2563EB` | `#1D4ED8` | `#FFFFFF` | `5.17:1` | `#1D4ED8` | `6.70:1` | `#0284C7` |
| **Emerald** | Dark | `#10B981` | `#34D399` | `#042218` | `6.64:1` | `#34D399` | `9.24:1` | `#2DD4BF` |
| | Light | `#047857` | `#065F46` | `#FFFFFF` | `5.48:1` | `#046C4E` | `6.44:1` | `#0D9488` |
| **Amber** | Dark | `#F59E0B` | `#FBBF24` | `#1A1102` | `8.69:1` | `#FBBF24` | `10.64:1` | `#FB923C` |
| | Light | `#B45309` | `#92400E` | `#FFFFFF` | `5.02:1` | `#92400E` | `7.09:1` | `#C2410C` |
| **Violet** | Dark | `#7C3AED` | `#6D28D9` | `#FFFFFF` | `5.70:1` | `#A78BFA` | `6.53:1` | `#818CF8` |
| | Light | `#6D28D9` | `#5B21B6` | `#FFFFFF` | `7.10:1` | `#5B21B6` | `8.98:1` | `#4F46E5` |
| **Rose** | Dark | `#E11D48` | `#BE123C` | `#FFFFFF` | `4.70:1` | `#FB7185` | `6.60:1` | `#F472B6` |
| | Light | `#BE123C` | `#9F1239` | `#FFFFFF` | `6.29:1` | `#9F1239` | `8.02:1` | `#DB2777` |
| **Slate** *(Monochrome)* | Dark | `#E2E8F0` | `#F1F5F9` | `#0F172A` | `14.48:1` | `#CBD5E1` | `11.96:1` | `#94A3B8` |
| | Light | `#334155` | `#1E293B` | `#FFFFFF` | `10.35:1` | `#334155` | `10.35:1` | `#64748B` |

---

## 3. Copy-Ready CSS Custom Properties & Tailwind Bridge

Drop the following block into `src/styles/tokens.css` (imported first in `src/index.css`).

```css
/* ==========================================================================
   NEXUS Design Tokens — Single Source of Truth
   ========================================================================== */

:root,
[data-theme="dark"] {
  color-scheme: dark;

  /* Surfaces (5-level depth hierarchy + sunken inset) */
  --bg-canvas: #0d0e11;
  --bg-sidebar: #111317;
  --bg-surface: #16181d;
  --bg-elevated: #1d2026;
  --bg-popover: #22262e;
  --bg-inset: #0a0b0e;
  --bg-scrim: rgba(0, 0, 0, 0.58);

  /* Hairline Borders */
  --border-subtle: rgba(255, 255, 255, 0.065);
  --border-default: rgba(255, 255, 255, 0.11);
  --border-strong: rgba(255, 255, 255, 0.19);

  /* Typography Ink */
  --text-primary: #f1f3f5;
  --text-secondary: #9da5b4;
  --text-tertiary: #868f9f;
  --text-disabled: #525866;

  /* Semantic Status */
  --status-success: #34d399;
  --status-success-bg: rgba(52, 211, 153, 0.12);
  --status-success-border: rgba(52, 211, 153, 0.28);

  --status-warning: #fbbf24;
  --status-warning-bg: rgba(251, 191, 36, 0.12);
  --status-warning-border: rgba(251, 191, 36, 0.28);

  --status-danger: #f87171;
  --status-danger-bg: rgba(248, 113, 113, 0.12);
  --status-danger-border: rgba(248, 113, 113, 0.30);
  --danger-solid: #dc2626;
  --danger-hover: #b91c1c;
  --danger-fg: #ffffff;

  --status-info: #60a5fa;
  --status-info-bg: rgba(96, 165, 250, 0.12);
  --status-info-border: rgba(96, 165, 250, 0.28);

  /* Charts (Neutral structural strokes) */
  --chart-grid: rgba(255, 255, 255, 0.06);
  --chart-axis: #868f9f;
  --chart-series-3: #34d399;
  --chart-series-4: #fbbf24;

  /* Restrained Shadows (depth via borders first; shadow only on floating layers) */
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.32);
  --shadow-popover: 0 8px 24px rgba(0, 0, 0, 0.45), 0 1px 2px rgba(0, 0, 0, 0.35);
  --shadow-modal: 0 20px 48px rgba(0, 0, 0, 0.62), 0 2px 6px rgba(0, 0, 0, 0.40);

  /* Typography Families */
  --font-sans: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", "Cantarell", "Noto Sans", system-ui, sans-serif;
  --font-mono: "JetBrains Mono", "Fira Code", "Cascadia Mono", ui-monospace, SFMono-Regular, Menlo, monospace;

  /* Radii (strict 3-tier scale + pill) */
  --radius-control: 6px;  /* buttons, inputs, badges, nav items */
  --radius-card: 8px;     /* cards, table wrappers, metric tiles, toast */
  --radius-panel: 10px;   /* modals, command palette, popovers, drawers */
  --radius-pill: 9999px;  /* status dots, toggle tracks */

  /* Motion (restrained, tactile, zero bounce) */
  --ease-out: cubic-bezier(0.16, 1, 0.3, 1);
  --duration-fast: 120ms;
  --duration-base: 160ms;
  --duration-panel: 180ms;

  /* Layout Geometry */
  --sidebar-width: 228px;
  --sidebar-collapsed: 56px;
  --topbar-height: 48px;
  --drawer-width: 440px;
}

[data-theme="light"] {
  color-scheme: light;

  --bg-canvas: #f7f8fa;
  --bg-sidebar: #f0f2f5;
  --bg-surface: #ffffff;
  --bg-elevated: #f3f4f6;
  --bg-popover: #ffffff;
  --bg-inset: #eceff3;
  --bg-scrim: rgba(15, 23, 42, 0.36);

  --border-subtle: rgba(15, 23, 42, 0.07);
  --border-default: rgba(15, 23, 42, 0.12);
  --border-strong: rgba(15, 23, 42, 0.22);

  --text-primary: #111318;
  --text-secondary: #4b5563;
  --text-tertiary: #616a78;
  --text-disabled: #9ca3af;

  --status-success: #047857;
  --status-success-bg: #ecfdf5;
  --status-success-border: #a7f3d0;

  --status-warning: #b45309;
  --status-warning-bg: #fffbeb;
  --status-warning-border: #fde68a;

  --status-danger: #b91c1c;
  --status-danger-bg: #fef2f2;
  --status-danger-border: #fecaca;
  --danger-solid: #b91c1c;
  --danger-hover: #991b1b;
  --danger-fg: #ffffff;

  --status-info: #1d4ed8;
  --status-info-bg: #eff6ff;
  --status-info-border: #bfdbfe;

  --chart-grid: rgba(15, 23, 42, 0.07);
  --chart-axis: #616a78;
  --chart-series-3: #047857;
  --chart-series-4: #b45309;

  --shadow-sm: 0 1px 2px rgba(15, 23, 42, 0.05);
  --shadow-popover: 0 8px 24px rgba(15, 23, 42, 0.10), 0 1px 3px rgba(15, 23, 42, 0.06);
  --shadow-modal: 0 20px 48px rgba(15, 23, 42, 0.16), 0 2px 6px rgba(15, 23, 42, 0.08);
}

/* ==========================================================================
   Configurable Accent Presets (Dark & Light Calibrated)
   ========================================================================== */

/* Cobalt (Default) */
:root,
[data-theme="dark"][data-accent="cobalt"] {
  --accent-solid: #2563eb;
  --accent-hover: #1d4ed8;
  --accent-fg: #ffffff;
  --accent-text: #60a5fa;
  --accent-muted: rgba(59, 130, 246, 0.14);
  --accent-border: rgba(96, 165, 250, 0.32);
  --accent-focus: rgba(96, 165, 250, 0.55);
  --chart-primary: #60a5fa;
  --chart-primary-fill: rgba(96, 165, 250, 0.12);
  --chart-secondary: #38bdf8;
}
[data-theme="light"][data-accent="cobalt"],
[data-theme="light"]:not([data-accent]) {
  --accent-solid: #2563eb;
  --accent-hover: #1d4ed8;
  --accent-fg: #ffffff;
  --accent-text: #1d4ed8;
  --accent-muted: rgba(37, 99, 235, 0.09);
  --accent-border: rgba(37, 99, 235, 0.26);
  --accent-focus: rgba(37, 99, 235, 0.40);
  --chart-primary: #2563eb;
  --chart-primary-fill: rgba(37, 99, 235, 0.10);
  --chart-secondary: #0284c7;
}

/* Emerald */
[data-theme="dark"][data-accent="emerald"] {
  --accent-solid: #10b981;
  --accent-hover: #34d399;
  --accent-fg: #042218;
  --accent-text: #34d399;
  --accent-muted: rgba(16, 185, 129, 0.14);
  --accent-border: rgba(52, 211, 153, 0.32);
  --accent-focus: rgba(52, 211, 153, 0.55);
  --chart-primary: #34d399;
  --chart-primary-fill: rgba(52, 211, 153, 0.12);
  --chart-secondary: #2dd4bf;
}
[data-theme="light"][data-accent="emerald"] {
  --accent-solid: #047857;
  --accent-hover: #065f46;
  --accent-fg: #ffffff;
  --accent-text: #046c4e;
  --accent-muted: rgba(4, 120, 87, 0.09);
  --accent-border: rgba(4, 120, 87, 0.26);
  --accent-focus: rgba(4, 120, 87, 0.40);
  --chart-primary: #059669;
  --chart-primary-fill: rgba(5, 150, 105, 0.10);
  --chart-secondary: #0d9488;
}

/* Amber */
[data-theme="dark"][data-accent="amber"] {
  --accent-solid: #f59e0b;
  --accent-hover: #fbbf24;
  --accent-fg: #1a1102;
  --accent-text: #fbbf24;
  --accent-muted: rgba(245, 158, 11, 0.14);
  --accent-border: rgba(251, 191, 36, 0.32);
  --accent-focus: rgba(251, 191, 36, 0.55);
  --chart-primary: #fbbf24;
  --chart-primary-fill: rgba(251, 191, 36, 0.12);
  --chart-secondary: #fb923c;
}
[data-theme="light"][data-accent="amber"] {
  --accent-solid: #b45309;
  --accent-hover: #92400e;
  --accent-fg: #ffffff;
  --accent-text: #92400e;
  --accent-muted: rgba(180, 83, 9, 0.09);
  --accent-border: rgba(180, 83, 9, 0.26);
  --accent-focus: rgba(180, 83, 9, 0.40);
  --chart-primary: #d97706;
  --chart-primary-fill: rgba(217, 119, 6, 0.10);
  --chart-secondary: #c2410c;
}

/* Violet */
[data-theme="dark"][data-accent="violet"] {
  --accent-solid: #7c3aed;
  --accent-hover: #6d28d9;
  --accent-fg: #ffffff;
  --accent-text: #a78bfa;
  --accent-muted: rgba(139, 92, 246, 0.15);
  --accent-border: rgba(167, 139, 250, 0.34);
  --accent-focus: rgba(167, 139, 250, 0.55);
  --chart-primary: #a78bfa;
  --chart-primary-fill: rgba(167, 139, 250, 0.12);
  --chart-secondary: #818cf8;
}
[data-theme="light"][data-accent="violet"] {
  --accent-solid: #6d28d9;
  --accent-hover: #5b21b6;
  --accent-fg: #ffffff;
  --accent-text: #5b21b6;
  --accent-muted: rgba(109, 40, 217, 0.09);
  --accent-border: rgba(109, 40, 217, 0.26);
  --accent-focus: rgba(109, 40, 217, 0.40);
  --chart-primary: #7c3aed;
  --chart-primary-fill: rgba(124, 58, 237, 0.10);
  --chart-secondary: #4f46e5;
}

/* Rose */
[data-theme="dark"][data-accent="rose"] {
  --accent-solid: #e11d48;
  --accent-hover: #be123c;
  --accent-fg: #ffffff;
  --accent-text: #fb7185;
  --accent-muted: rgba(244, 63, 94, 0.14);
  --accent-border: rgba(251, 113, 133, 0.32);
  --accent-focus: rgba(251, 113, 133, 0.55);
  --chart-primary: #fb7185;
  --chart-primary-fill: rgba(251, 113, 133, 0.12);
  --chart-secondary: #f472b6;
}
[data-theme="light"][data-accent="rose"] {
  --accent-solid: #be123c;
  --accent-hover: #9f1239;
  --accent-fg: #ffffff;
  --accent-text: #9f1239;
  --accent-muted: rgba(190, 18, 60, 0.09);
  --accent-border: rgba(190, 18, 60, 0.26);
  --accent-focus: rgba(190, 18, 60, 0.40);
  --chart-primary: #e11d48;
  --chart-primary-fill: rgba(225, 29, 72, 0.10);
  --chart-secondary: #db2777;
}

/* Slate (Monochrome Architectural) */
[data-theme="dark"][data-accent="slate"] {
  --accent-solid: #e2e8f0;
  --accent-hover: #f1f5f9;
  --accent-fg: #0f172a;
  --accent-text: #cbd5e1;
  --accent-muted: rgba(203, 213, 225, 0.12);
  --accent-border: rgba(203, 213, 225, 0.28);
  --accent-focus: rgba(203, 213, 225, 0.50);
  --chart-primary: #cbd5e1;
  --chart-primary-fill: rgba(203, 213, 225, 0.10);
  --chart-secondary: #94a3b8;
}
[data-theme="light"][data-accent="slate"] {
  --accent-solid: #334155;
  --accent-hover: #1e293b;
  --accent-fg: #ffffff;
  --accent-text: #334155;
  --accent-muted: rgba(51, 65, 85, 0.09);
  --accent-border: rgba(51, 65, 85, 0.24);
  --accent-focus: rgba(51, 65, 85, 0.38);
  --chart-primary: #475569;
  --chart-primary-fill: rgba(71, 85, 105, 0.10);
  --chart-secondary: #64748b;
}

/* Reduced Motion Respect */
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after {
    animation-duration: 0.01ms !important;
    animation-iteration-count: 1 !important;
    transition-duration: 0.01ms !important;
    scroll-behavior: auto !important;
  }
}

/* Tabular Numeric Utility (mandatory for all live telemetry & byte columns) */
.tabular {
  font-variant-numeric: tabular-nums;
  font-feature-settings: "tnum" 1, "zero" 1;
}
```

### 3.1 Tailwind CSS Token Bridge

#### Option A — Tailwind CSS v4 (`@theme inline` in `src/index.css`)
```css
@import "tailwindcss";
@import "./styles/tokens.css";

@theme inline {
  --color-canvas: var(--bg-canvas);
  --color-sidebar: var(--bg-sidebar);
  --color-surface: var(--bg-surface);
  --color-elevated: var(--bg-elevated);
  --color-popover: var(--bg-popover);
  --color-inset: var(--bg-inset);

  --color-border-subtle: var(--border-subtle);
  --color-border-default: var(--border-default);
  --color-border-strong: var(--border-strong);

  --color-ink-primary: var(--text-primary);
  --color-ink-secondary: var(--text-secondary);
  --color-ink-tertiary: var(--text-tertiary);
  --color-ink-disabled: var(--text-disabled);

  --color-accent: var(--accent-solid);
  --color-accent-hover: var(--accent-hover);
  --color-accent-fg: var(--accent-fg);
  --color-accent-text: var(--accent-text);
  --color-accent-muted: var(--accent-muted);
  --color-accent-border: var(--accent-border);

  --color-success: var(--status-success);
  --color-warning: var(--status-warning);
  --color-danger: var(--status-danger);
  --color-info: var(--status-info);

  --font-sans: var(--font-sans);
  --font-mono: var(--font-mono);

  --radius-control: var(--radius-control);
  --radius-card: var(--radius-card);
  --radius-panel: var(--radius-panel);
}
```

#### Option B — Tailwind CSS v3 (`tailwind.config.ts`)
```ts
// theme.extend excerpt
colors: {
  canvas: "var(--bg-canvas)",
  sidebar: "var(--bg-sidebar)",
  surface: "var(--bg-surface)",
  elevated: "var(--bg-elevated)",
  popover: "var(--bg-popover)",
  inset: "var(--bg-inset)",
  "border-subtle": "var(--border-subtle)",
  "border-default": "var(--border-default)",
  "border-strong": "var(--border-strong)",
  ink: {
    primary: "var(--text-primary)",
    secondary: "var(--text-secondary)",
    tertiary: "var(--text-tertiary)",
    disabled: "var(--text-disabled)",
  },
  accent: {
    DEFAULT: "var(--accent-solid)",
    hover: "var(--accent-hover)",
    fg: "var(--accent-fg)",
    text: "var(--accent-text)",
    muted: "var(--accent-muted)",
    border: "var(--accent-border)",
  },
  status: {
    success: "var(--status-success)",
    warning: "var(--status-warning)",
    danger: "var(--status-danger)",
    info: "var(--status-info)",
  },
},
borderRadius: {
  control: "var(--radius-control)",
  card: "var(--radius-card)",
  panel: "var(--radius-panel)",
},
fontFamily: {
  sans: ["var(--font-sans)"],
  mono: ["var(--font-mono)"],
},
```

---

## 4. Typography Scale & Numeric Rules

Desktop control centers succeed or fail on typographic discipline. NEXUS uses a **compact, high-legibility desktop scale** anchored at `13px` body size (not bloated 16px marketing copy).

| Role | Size / Line-Height | Weight | Tracking | Font & Rules |
| :--- | :--- | :--- | :--- | :--- |
| **Page Title** | `18px / 24px` | `600` | `-0.015em` | Sans (`--text-primary`). Single line in view header. |
| **Section Heading** | `14px / 20px` | `600` | `-0.01em` | Sans (`--text-primary`). Panel/card headers. |
| **Compact KPI Value** | `22px / 26px` | `600` | `-0.02em` | Sans or Mono + **`tabular-nums`**. Never exceeds `24px`. |
| **Body / Table Primary** | `13px / 18px` | `400` / `500` | `0` | Sans (`--text-primary`). Row names, form labels, nav links. |
| **Secondary Metadata** | `12px / 16px` | `400` | `0` | Sans (`--text-secondary`). Package summaries, paths, subtitles. |
| **Group Label / Table Header** | `11px / 14px` | `600` | `+0.04em` | Sans uppercase (`--text-tertiary`). Sidebar groups, `<th>`. |
| **Micro Badge / Shortcut** | `11px / 14px` | `500` | `+0.01em` | Sans or Mono. Origin pills (`Flatpak`, `Pacman`), `<kbd>`. |
| **Technical / Code / Telemetry** | `12px / 18px` | `400` / `500` | `0` | **`--font-mono` + `tabular-nums`**. Commands, PIDs, IPs, byte counts, unit names, paths, terminal. |

### Mandatory `tabular-nums` Rule
Every dynamically changing or vertically aligned number **MUST** apply `.tabular` (`font-variant-numeric: tabular-nums`):
- CPU %, RAM GiB / %, Swap, GPU %, VRAM, Temperatures (°C), Fan RPM
- Disk I/O (MB/s), Network RX/TX (KB/s, MB/s), Storage sizes (`MiB` / `GiB`)
- PIDs, thread counts, process uptime, timestamps, package version columns, exit codes

---

## 5. Spacing Grid, Geometry & Motion

### 5.1 4px Base Spacing System
- `4px` (`1`): Tight icon-to-label gap inside badges, inline metric unit gap
- `8px` (`2`): Standard icon-to-label gap in buttons/nav, tight element stack
- `12px` (`3`): Compact card internal padding (metric tiles), toolbar gaps, table cell horizontal padding
- `16px` (`4`): Standard panel padding, gap between sibling cards in grid
- `20px` (`5`): Main workspace horizontal/vertical viewport padding (`20px 24px` on ≥ 1280px)
- `24px` (`6`): Major section vertical separation

### 5.2 Border-Radius & Stroke Rules
- **Controls (`6px` / `--radius-control`)**: Buttons, inputs, search bars, sidebar nav items, badges, segmented control pills, `<kbd>` chips.
- **Containers (`8px` / `--radius-card`)**: Telemetry cards, table frames, callout banners, toast notifications.
- **Overlays (`10px` / `--radius-panel`)**: Confirmation modals, Command Palette, context menus, slide-over drawer inner cards.
- **Hairline Borders**: Always `1px solid var(--border-subtle)` or `var(--border-default)`. Never `2px` card borders except for explicit `:focus-visible` outlines (`2px solid var(--accent-focus)` with `1px` offset).

### 5.3 Motion Timing Contract
- Hover / active state transitions: `120ms var(--ease-out)` (`background-color`, `border-color`, `color` only).
- Sidebar collapse, tab underline, disclosure expand: `160ms var(--ease-out)`.
- Modal / Command Palette / Detail Drawer entrance: `180ms var(--ease-out)` (subtle `opacity: 0 -> 1` + `translateY(4px) -> 0` or `translateX(16px) -> 0`).
- **Zero decorative loops**: No pulsing glow rings, no floating idle animations, no spring/overshoot bounce. Only deterministic progress bars or quiet linear shimmer skeletons during actual async I/O.

---

## 6. Application Shell & Layout Architecture

```
+----------------------+--------------------------------------------------------------+
|  NEXUS          [≡]  |  Page Title / Context    [ Search or Ctrl+K... ]  [Ops] [↻]  | <- 48px Topbar
+----------------------+--------------------------------------------------------------+
|  MONITOR             |                                                              |
|   ● Overview         |   Main Workspace Canvas (--bg-canvas)                        |
|   ○ Processes        |   Padding: 20px 24px (16px at <1100px)                       |
|   ○ Network          |   Max readable form width: 1120px; tables fluid to 100%      |
|                      |                                                              |
|  SOFTWARE & STORAGE  |   [ Metric Strip / Summary Cards ]                           |
|   ○ Software Library |                                                              |
|   ○ Package Center   |   [ Primary Content Panel / Virtualized DataTable ]          |
|   ○ Installers       |                                             +----------------+
|   ○ Storage          |                                             | Optional       |
|                      |                                             | Slide-over     |
|  SYSTEM & ADMIN      |                                             | Detail Drawer  |
|   ○ System Packages  |                                             | (440px)        |
|   ○ Services         |                                             +----------------+
|                      |                                                              |
|  TOOLS               |                                                              |
|   ○ Terminal         |                                                              |
|   ○ Automation       |                                                              |
|   ○ AI Assistant *   |                                                              |
|----------------------|                                                              |
|  ⚙ Settings          |  Footer pinned (host distro badge + active op status pill)   |
+----------------------+--------------------------------------------------------------+
  228px (56px collapsed)
```

### 6.1 Collapsible Sidebar (`228px` expanded / `56px` collapsed)
- **Background**: `--bg-sidebar` with `1px solid var(--border-subtle)` right border.
- **Navigation Grouping** (12 modules + Settings footer; total height ~592px fits inside `640px` min window without forced scrolling):
  1. **MONITOR**: `Overview`, `Processes`, `Network`
  2. **SOFTWARE & STORAGE**: `Software Library`, `Package Center`, `Installers`, `Storage`
  3. **SYSTEM & ADMIN**: `System Packages`, `Services`
  4. **TOOLS**: `Terminal`, `Automation`, `AI Assistant` *(hidden cleanly when disabled in Settings)*
  5. **Pinned Footer**: `Settings` + quiet host indicator (e.g., distro name + active background operation spinner if running).
- **Nav Item Geometry**: Height `32px`, horizontal padding `10px`, `--radius-control` (`6px`), icon `16px` stroke `1.75px` (`lucide-react`).
  - **Active state**: Background `--accent-muted`, text `--text-primary` (`500`), icon `--accent-text`, plus a crisp `2px × 16px` vertical indicator bar on the left edge in `--accent-solid` (never heavy full-row bright fill).
  - **Hover state**: Background `var(--bg-elevated)` with `--text-primary`.
  - **Collapsed mode (`56px`)**: Icon-only centered buttons (`36px × 32px`), group labels replaced by hairline `1px` dividers, tooltip showing label + shortcut on hover.

### 6.2 Slim Contextual Top Bar (`48px`)
- **Background**: `--bg-canvas` with `1px solid var(--border-subtle)` bottom border.
- **Left**: Current view title (`15px` semibold) + optional compact view count badge (e.g., `142 apps` in `--text-tertiary` tabular).
- **Center / Right**:
  - **Command Palette / Quick Search Trigger**: `260px` pill/input button (`30px` height, `--bg-inset`, `1px solid var(--border-default)`, `--radius-control`) displaying `Search apps, packages, commands...` and right-aligned `<kbd>Ctrl K</kbd>`.
  - **Contextual Primary Action** (0–1 primary button per view, e.g., `Check Updates`, `New Task`, `Rescan`—never a row of 6 competing buttons).
  - **Background Operations Indicator**: Quiet clickable pill only when a package/cleanup/scan job is active (`Updating 3 packages...`).

### 6.3 Responsive Breakpoints (`960px` to `2560px+`)
| Viewport Width | Sidebar Behavior | Workspace Padding | Card Grid Columns | Detail Drawer Behavior |
| :--- | :--- | :--- | :--- | :--- |
| **960px – 1119px** *(Min Window)* | Auto-collapses to `56px` (user can expand as overlay) | `16px` | 2-column metric grid | Overlay drawer with subtle scrim (`400px`) |
| **1120px – 1599px** *(Standard Laptop/Desktop)* | Expanded `228px` (collapsible via `Ctrl+B`) | `20px 24px` | 3–4 column metric grid | Push or overlay drawer (`440px`) |
| **1600px – 2560px+** *(Ultrawide / 4K)* | Expanded `228px` | `24px 32px` | 4-column metrics; content container capped at `1680px` centered (except Terminal/Tables which can stretch cleanly) | Persistent split-pane detail drawer (`460px`) without obscuring primary columns |

---

## 7. Core Component Specifications

### 7.1 Virtualized DataTable (`@tanstack/react-virtual`)
Used across **Processes**, **Software Library**, **System Packages**, **Services**, **Installers**, and **Storage Breakdown**.
- **Container**: `--bg-surface`, `1px solid var(--border-default)`, `--radius-card` (`8px`), `overflow: hidden`.
- **Sticky Header**: Height `34px`, `--bg-elevated`, `1px solid var(--border-default)` bottom rule. Labels `11px` semibold uppercase (`+0.04em`, `--text-tertiary`). Sortable headers show a subtle `12px` directional chevron (`--text-primary` when active).
- **Rows**: Fixed height `40px` (compact telemetry/packages) or `48px` (Application rows with icon + subtitle) for deterministic virtualization. Separated by `1px solid var(--border-subtle)`.
  - Hover: `--bg-elevated` (`120ms`).
  - Selected: `--accent-muted` with `inset 2px 0 0 var(--accent-solid)`.
  - Keyboard Navigation: `↑`/`↓` moves selection, `Enter` opens Detail Drawer, `Space` toggles multi-select where supported.
- **Column Alignment**: Text & badges left-aligned; all numeric metrics (`CPU %`, `RAM`, `Size`, `PID`, `Version`) **right-aligned** with `.tabular` and `font-mono` (or tabular sans for percentages).
- **Filter Toolbar** (immediately above table, `margin-bottom: 12px`): Inline filter input (`240px`), segmented origin/status filter pills (e.g., `All`, `Native`, `Flatpak`, `AppImage`, `Snap`), and right-aligned item count (`Showing 84 of 142`).

### 7.2 Application Row & Slide-Over Detail Drawer
- **Application Row (`48px` height)**:
  - Left: `28px × 28px` crisp app icon (with clean neutral monogram fallback if icon missing—never broken image icons) + App Name (`13px` medium `--text-primary`) + muted summary/ID (`12px` `--text-tertiary`, single-line ellipsis).
  - Middle: Origin Badge (`Native`, `Flatpak`, `Snap`, `AppImage`, `Manual`) using restrained tinted pill (`20px` height, `11px` medium, `1px` subtle border—never loud saturated blocks). Multi-source deduplicated apps show primary origin + `+1 source` muted indicator.
  - Right: Right-aligned tabular `Installed Size` + `Version` + subtle hover-revealed action buttons (`Launch`, `Details`, `...`).
- **Slide-Over Detail Drawer (`440px` width)**:
  - Slides from right (`180ms var(--ease-out)`), `--bg-surface` with `1px solid var(--border-default)` left border and `--shadow-popover`.
  - **Header**: `40px` icon, App Name, canonical ID (`org.mozilla.firefox`), version, origin pills, and `Esc` / close button.
  - **Primary Action Bar**: `Launch` (primary or secondary), `Open Location`, `Uninstall` (danger ghost button triggering Safe Confirmation Modal).
  - **Structured Key-Value Metadata Grid**: Source backend, install path (copyable monospace), `.desktop` path, license/maintainer, install date, duplicate source switcher if multiple origins exist.
  - **Honest Storage Breakdown Block**: Horizontal segmented bar + tabular breakdown separating:
    1. Application Binaries
    2. Shared Runtime *(explicitly labeled "Shared across N apps — not freed unless last dependent removed")*
    3. User Config & Data (`~/.config`, `~/.local/share`, `~/.var/app`)
    4. Reclaimable Cache

### 7.3 Metric Sparklines & Live Charts (SVG / Canvas)
Used in **Overview**, **Processes**, **Network**, and **Storage**.
- **Visual Style**: Flat architectural precision.
  - Primary series stroke: `1.5px` crisp vector line in `--chart-primary` with subtle flat-to-transparent vertical area tint (`--chart-primary-fill`, max opacity `0.14`, **zero neon glow filters**).
  - Secondary series (e.g., RX vs. TX, Read vs. Write, RAM vs. Swap): `1.5px` in `--chart-secondary` (solid or `3 3` dashed for secondary overlay).
  - Gridlines: Horizontal-only `1px` rules in `--chart-grid` (3–4 intervals max, e.g., `0%`, `50%`, `100%` or auto-scaled throughput ceiling).
  - Axis & Hover Labels: `11px` `--font-mono` `.tabular` in `--chart-axis`. Never distort scale silently—if auto-scaling (e.g., network throughput), always print the live peak ceiling in the top-right corner (`Max: 14.2 MB/s`).
- **Sparklines (in Overview Tiles & Process Rows)**:
  - `60` sample ring buffer, height `28px–36px`, `1.5px` stroke, no axes, right-aligned live numeric value beside it.
- **Performance Rule**: Pause canvas/SVG repaints when tab is hidden or window minimized; render high-frequency multi-core grids via `<canvas>` DPR-scaled or memoized lightweight SVG paths.

### 7.4 Safe Confirmation Modal (Destructive & Privileged Operations)
Mandatory before **every** package install/removal, service stop/disable on system units, installer deletion, cache purge, or process `SIGKILL`.
- **Container**: Width `480px` (`max-width: calc(100vw - 32px)`), `--bg-popover`, `1px solid var(--border-strong)`, `--radius-panel` (`10px`), `--shadow-modal`, centered over `--bg-scrim`.
- **Mandatory Anatomy**:
  1. **Clear Action Header**: Icon + explicit verb & target (e.g., `Uninstall VLC Media Player?`, `Purge Pacman Package Cache?`).
  2. **Essential / Risk Banner** *(when applicable)*: Full-width `--status-danger-bg` + `1px solid var(--status-danger-border)` callout if target is an essential system package, has reverse dependencies (`Required by: plasma-desktop, ...`), or requires root via Polkit (`Authentication required via Polkit`).
  3. **Impact Summary Grid**:
     - Affected targets / reverse dependencies count
     - Honest disk space delta (`+412.6 MiB freed` or `-88.4 MiB disk used`)
     - Optional checkbox for user data cleanup (default **unchecked** for safety: `Also remove user config in ~/.config/vlc (1.4 MiB)`).
  4. **Exact Command Preview**: Sunken `--bg-inset` monospace box showing the exact parameterized command array to be invoked (e.g., `pkexec pacman -Rns --noconfirm vlc`) with a one-click copy icon—zero black-box magic.
  5. **Footer Buttons**: `Cancel` (secondary, default focus on destructive modals!) + explicit danger/confirm CTA (`Uninstall Package` / `Authenticate & Run`, never vague `"OK"` or `"Yes"`).

### 7.5 Context Menu & Command Palette (`Ctrl+K`)
- **Context Menu**: `--bg-popover`, `1px solid var(--border-default)`, `--radius-panel` (`10px`), padding `4px`, min-width `196px`, `--shadow-popover`. Items `30px` height, `--radius-control` (`6px`), icon `14px`, right-aligned shortcut hint (`--text-tertiary`). Destructive actions separated by `1px solid var(--border-subtle)` divider and colored `--status-danger`.
- **Command Palette (`Ctrl+K`)**: Centered modal (`560px` wide, top offset `14vh`). Live input at top (`44px`), grouped instant results (`Navigation`, `Installed Applications`, `System Actions`, `Services`, `Commands`), arrow-key navigation + `Enter` execute + `Esc` dismiss.

### 7.6 Global Keyboard Shortcut Map

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + K` | Global | Open / close Command Palette |
| `Ctrl + B` | Global | Toggle sidebar expanded / collapsed |
| `Ctrl + ,` | Global | Open Settings |
| `Ctrl + F` | Active View | Focus in-view search / filter input |
| `Ctrl + R` | Active View | Refresh current view data |
| `Ctrl + \`` | Global | Jump to Integrated Terminal |
| `Alt + 1` … `Alt + 9` | Global | Direct jump to primary sidebar views |
| `↑` / `↓` & `Enter` | Tables / Lists | Navigate rows & open Detail Drawer |
| `Esc` | Global | Close Modal → Context Menu → Detail Drawer → Clear Filter |

### 7.7 Toast Notifications
- **Position**: Bottom-right (`16px` inset), stacked max `3` visible, `340px` width.
- **Visual**: `--bg-popover`, `1px solid var(--border-default)`, `--radius-card` (`8px`), `--shadow-popover`, crisp `16px` status icon (`--status-success` / `--status-warning` / `--status-danger` / `--status-info`), concise title + optional 1-line detail + optional action button (`View Log`, `Undo`) + close `×`.
- **Timing**: Info/Success auto-dismiss after `4000ms` (paused on hover); Errors persist until manually dismissed so users never miss a failed system operation.

### 7.8 Loading Skeletons & Honest Empty / Unsupported States
- **Loading Skeletons**: Match exact final geometry (e.g., `40px` table rows, `22px` KPI bars) using `--bg-elevated` with a quiet, low-contrast horizontal opacity pulse (`0.45 -> 0.85`, `1.4s ease-in-out`, disabled under `prefers-reduced-motion`). Never use centered spinning wheels that collapse layout height.
- **Empty States**: Clean `32px` muted icon (`--text-tertiary`), concise 1-line title (`No downloaded installers found`), 1-line factual explanation (`Scanned ~/Downloads for .deb, .rpm, .AppImage, and .pkg.tar.zst files.`), and 1 relevant action (`Change Scan Folders` or `Rescan`).
- **Honest Unsupported / Permission States**: When hardware sensors, GPU telemetry, Snap, or Flatpak are absent on the host Linux system, display a calm, matter-of-fact inline notice (`Flatpak is not installed on this system` / `GPU power sensor unavailable on this kernel driver`)—**never display synthetic `0°C` / `0%` metrics or fake demo data**.

---

## 8. Embedded Terminal Theme Synchronization (`xterm.js`)

The Integrated Terminal (`portable-pty` + `@xterm/xterm`) uses a dedicated high-legibility palette derived from NEXUS's tokens so ANSI output remains sharp in both Dark and Light modes:

| `xterm.js` Key | Dark Theme | Light Theme |
| :--- | :--- | :--- |
| `background` | `#0A0B0E` (`--bg-inset`) | `#FFFFFF` (`--bg-surface`) |
| `foreground` | `#E6E9EF` | `#181A20` |
| `cursor` / `cursorAccent` | `var(--accent-text)` / `#0A0B0E` | `var(--accent-solid)` / `#FFFFFF` |
| `selectionBackground` | `rgba(96, 165, 250, 0.25)` | `rgba(37, 99, 235, 0.18)` |
| `black` / `brightBlack` | `#1D2026` / `#646D7D` | `#1E222A` / `#616A78` |
| `red` / `green` / `yellow` | `#F87171` / `#34D399` / `#FBBF24` | `#B91C1C` / `#047857` / `#B45309` |
| `blue` / `magenta` / `cyan` | `#60A5FA` / `#C084FC` / `#38BDF8` | `#1D4ED8` / `#7E22CE` / `#0369A1` |
| `fontFamily` / `fontSize` | `JetBrains Mono, ui-monospace, monospace` · `13px` · `lineHeight: 1.4` | Same |

---

## 9. Visual Quality Checklist for `ui-studio` (Wave 2 Verification)

Before marking any view complete, verify every item:
- [ ] Both `[data-theme="dark"]` and `[data-theme="light"]` render with crisp contrast and zero hardcoded Tailwind grays (`bg-gray-900`, `text-white`, `bg-slate-800` forbidden—use semantic tokens only).
- [ ] Switching all 6 `data-accent` presets updates primary buttons, active nav indicators, focus rings, and chart strokes cleanly without contrast regressions.
- [ ] Zero forbidden patterns (no glassmorphism cards, no neon glows, no rainbow badges, no nested cards inside cards, no oversized vanity KPI text).
- [ ] All numeric telemetry, sizes, PIDs, and timestamps use `.tabular` (`tabular-nums`) and right-align in tables.
- [ ] Window resizes cleanly down to `960×640` with zero horizontal overflow or clipped controls.
- [ ] Destructive/privileged flows open the **Safe Confirmation Modal** with exact command preview and honest impact readout.
- [ ] Missing tools/sensors render honest Empty/Unsupported states rather than fabricated numbers.
