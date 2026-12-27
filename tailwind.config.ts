import type { Config } from "tailwindcss";

const config: Config = {
  darkMode: ["class", '[data-theme="dark"]'],
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: ["var(--font-sans)"],
        mono: ["var(--font-mono)"],
      },
      colors: {
        canvas: "var(--bg-canvas)",
        sidebar: "var(--bg-sidebar)",
        surface: "var(--bg-surface)",
        elevated: "var(--bg-elevated)",
        popover: "var(--bg-popover)",
        inset: "var(--bg-inset)",
        scrim: "var(--bg-scrim)",
        border: {
          DEFAULT: "var(--border-default)",
          subtle: "var(--border-subtle)",
          default: "var(--border-default)",
          strong: "var(--border-strong)",
        },
        ink: {
          primary: "var(--text-primary)",
          secondary: "var(--text-secondary)",
          tertiary: "var(--text-tertiary)",
          disabled: "var(--text-disabled)",
        },
        accent: {
          DEFAULT: "var(--accent-solid)",
          solid: "var(--accent-solid)",
          hover: "var(--accent-hover)",
          fg: "var(--accent-fg)",
          text: "var(--accent-text)",
          muted: "var(--accent-muted)",
          border: "var(--accent-border)",
          focus: "var(--accent-focus)",
        },
        danger: {
          solid: "var(--danger-solid)",
          hover: "var(--danger-hover)",
          fg: "var(--danger-fg)",
        },
        status: {
          success: "var(--status-success)",
          "success-bg": "var(--status-success-bg)",
          "success-border": "var(--status-success-border)",
          warning: "var(--status-warning)",
          "warning-bg": "var(--status-warning-bg)",
          "warning-border": "var(--status-warning-border)",
          danger: "var(--status-danger)",
          "danger-bg": "var(--status-danger-bg)",
          "danger-border": "var(--status-danger-border)",
          info: "var(--status-info)",
          "info-bg": "var(--status-info-bg)",
          "info-border": "var(--status-info-border)",
        },
      },
      borderRadius: {
        control: "var(--radius-control)",
        card: "var(--radius-card)",
        panel: "var(--radius-panel)",
        pill: "var(--radius-pill)",
      },
      boxShadow: {
        subtle: "var(--shadow-sm)",
        popover: "var(--shadow-popover)",
        modal: "var(--shadow-modal)",
      },
      transitionTimingFunction: {
        studio: "var(--ease-out)",
      },
      transitionDuration: {
        fast: "var(--duration-fast)",
        base: "var(--duration-base)",
        panel: "var(--duration-panel)",
      },
    },
  },
  plugins: [],
};

export default config;
