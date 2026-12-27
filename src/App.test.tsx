import "@testing-library/jest-dom/vitest";
import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import App from "./App";

describe("NEXUS App Shell", () => {
  it("shows honest non-deceptive runtime banner outside Tauri and navigates cleanly via sidebar & shortcuts", async () => {
    render(<App />);

    // Honest browser preview notice instead of synthetic metrics
    expect(
      screen.getByTestId("runtime-unavailable-banner"),
    ).toHaveTextContent(
      /Desktop runtime required \(Tauri IPC unavailable in standalone browser\)/i,
    );

    // Sidebar navigation into AI Assistant (optional local-first empty state)
    fireEvent.click(screen.getByRole("button", { name: /AI Assistant/i }));
    await waitFor(() => {
      expect(
        screen.getByText(/Optional Local-First AI Assistant Is Disabled/i),
      ).toBeInTheDocument();
    });

    // Ctrl+K opens Command Palette
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const paletteInput = screen.getByLabelText("Command Palette Search");
    expect(paletteInput).toBeInTheDocument();

    // Navigate to Settings via Command Palette
    fireEvent.change(paletteInput, { target: { value: "Settings" } });
    fireEvent.keyDown(paletteInput, { key: "Enter" });

    await waitFor(() => {
      expect(
        screen.getByText(/Appearance & Studio Theme/i),
      ).toBeInTheDocument();
    });

    // Ctrl+B toggles sidebar collapse
    const sidebar = screen.getByLabelText("Primary Navigation");
    const initialWidth = sidebar.style.width;
    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(sidebar.style.width).not.toBe(initialWidth);
  });
});
