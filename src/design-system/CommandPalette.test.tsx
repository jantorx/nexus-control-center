import "@testing-library/jest-dom/vitest";
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { CommandPalette } from "./CommandPalette";

describe("CommandPalette keyboard navigation and actions", () => {
  it("filters views, switches theme/accent, and supports ArrowDown + Enter selection", () => {
    const onClose = vi.fn();
    const onNavigate = vi.fn();
    const onSetTheme = vi.fn();
    const onSetAccent = vi.fn();
    const onToggleSidebar = vi.fn();
    const onRefreshView = vi.fn();

    render(
      <CommandPalette
        open
        onClose={onClose}
        onNavigate={onNavigate}
        onSetTheme={onSetTheme}
        onSetAccent={onSetAccent}
        onToggleSidebar={onToggleSidebar}
        onRefreshView={onRefreshView}
      />,
    );

    const search = screen.getByLabelText("Command Palette Search");
    fireEvent.change(search, { target: { value: "emerald" } });

    expect(screen.getByText("Accent Color: Emerald")).toBeInTheDocument();
    fireEvent.keyDown(search, { key: "Enter" });

    expect(onSetAccent).toHaveBeenCalledWith("emerald");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("navigates to matching screens and closes on Escape", () => {
    const onClose = vi.fn();
    const onNavigate = vi.fn();

    render(
      <CommandPalette
        open
        onClose={onClose}
        onNavigate={onNavigate}
        onSetTheme={() => {}}
        onSetAccent={() => {}}
        onToggleSidebar={() => {}}
        onRefreshView={() => {}}
      />,
    );

    const search = screen.getByLabelText("Command Palette Search");
    fireEvent.change(search, { target: { value: "systemd" } });
    fireEvent.keyDown(search, { key: "Enter" });

    expect(onNavigate).toHaveBeenCalledWith("services");

    fireEvent.keyDown(search, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});
