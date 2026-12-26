import type { Config } from "tailwindcss";

const config: Config = {
  darkMode: ["class", '[data-theme="dark"]'],
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: [
          "Inter",
          "system-ui",
          "-apple-system",
          "BlinkMacSystemFont",
          "Segoe UI",
          "Roboto",
          "sans-serif",
        ],
        mono: [
          "JetBrains Mono",
          "ui-monospace",
          "SFMono-Regular",
          "Menlo",
          "Monaco",
          "Consolas",
          "monospace",
        ],
      },
      colors: {
        canvas: "var(--nexus-canvas)",
        sidebar: "var(--nexus-sidebar)",
        surface: "var(--nexus-surface)",
        elevated: "var(--nexus-elevated)",
        popover: "var(--nexus-popover)",
        accent: {
          DEFAULT: "var(--nexus-accent)",
          hover: "var(--nexus-accent-hover)",
          muted: "var(--nexus-accent-muted)",
          foreground: "var(--nexus-accent-fg)",
        },
        border: {
          DEFAULT: "var(--nexus-border)",
          subtle: "var(--nexus-border-subtle)",
          strong: "var(--nexus-border-strong)",
        },
        text: {
          primary: "var(--nexus-text-primary)",
          secondary: "var(--nexus-text-secondary)",
          muted: "var(--nexus-text-muted)",
        },
        status: {
          success: "var(--nexus-success)",
          warning: "var(--nexus-warning)",
          danger: "var(--nexus-danger)",
          info: "var(--nexus-info)",
        },
      },
      borderRadius: {
        control: "6px",
        card: "8px",
        panel: "10px",
      },
    },
  },
  plugins: [],
};

export default config;
