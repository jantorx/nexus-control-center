import "@testing-library/jest-dom/vitest";
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { ConfirmPlanModal } from "./ConfirmPlanModal";

describe("ConfirmPlanModal safety guarantees", () => {
  it("renders exact argv command preview, focuses Cancel by default, and keeps optional user-data cleanup unchecked", () => {
    const onConfirm = vi.fn();
    const onClose = vi.fn();

    function Wrapper() {
      const [removeData, setRemoveData] = useState(false);
      return (
        <ConfirmPlanModal
          open
          onClose={onClose}
          onConfirm={onConfirm}
          title="Uninstall VLC Media Player?"
          riskLevel="caution"
          requiresElevation
          affectedItems={["vlc", "vlc-plugins"]}
          reverseDependencies={["kde-media-meta"]}
          spaceDeltaBytes={412 * 1024 * 1024}
          commands={[["pkexec", "pacman", "-Rns", "--noconfirm", "vlc"]]}
          optionalCheckboxes={[
            {
              id: "user-data",
              label: "Also remove user config & data (1.4 MiB)",
              detail: "~/.config/vlc",
              checked: removeData,
              onChange: setRemoveData,
            },
          ]}
          confirmLabel="Authenticate & Uninstall"
          confirmVariant="danger"
        />
      );
    }

    render(<Wrapper />);

    // Exact command preview rendered
    expect(screen.getByTestId("confirm-command-preview")).toHaveTextContent(
      "pkexec pacman -Rns --noconfirm vlc",
    );
    // Polkit notice & reverse dependencies displayed
    expect(
      screen.getByText(/Authentication required via Polkit/i),
    ).toBeInTheDocument();
    expect(screen.getByText(/kde-media-meta/)).toBeInTheDocument();

    // Cancel receives default focus on destructive modal
    const cancelBtn = screen.getByRole("button", { name: "Cancel" });
    expect(document.activeElement).toBe(cancelBtn);

    // Optional user-data checkbox starts UNCHECKED
    const checkbox = screen.getByRole("checkbox", {
      name: /Also remove user config & data/i,
    });
    expect(checkbox).not.toBeChecked();

    fireEvent.click(checkbox);
    expect(checkbox).toBeChecked();

    // Confirm triggers callback only when clicked
    const confirmBtn = screen.getByRole("button", {
      name: "Authenticate & Uninstall",
    });
    expect(confirmBtn).toBeEnabled();
    fireEvent.click(confirmBtn);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("strictly disables Confirm when blocked by safety policy or typed confirmation mismatches", () => {
    const onConfirm = vi.fn();

    const { rerender } = render(
      <ConfirmPlanModal
        open
        onClose={() => {}}
        onConfirm={onConfirm}
        title="Remove systemd?"
        isEssential
        isBlocked
        blockReason="systemd is an essential init system package."
        confirmLabel="Remove Package"
      />,
    );

    expect(
      screen.getByText(/Operation Blocked by Safety Policy/i),
    ).toBeInTheDocument();
    expect(
      screen.getByText("systemd is an essential init system package."),
    ).toBeInTheDocument();

    const blockedBtn = screen.getByRole("button", { name: "Remove Package" });
    expect(blockedBtn).toBeDisabled();
    fireEvent.click(blockedBtn);
    expect(onConfirm).not.toHaveBeenCalled();

    // Typed confirmation guard
    rerender(
      <ConfirmPlanModal
        open
        onClose={() => {}}
        onConfirm={onConfirm}
        title="Purge all caches?"
        isBlocked={false}
        requireTypedConfirmation="PURGE"
        confirmLabel="Purge Now"
      />,
    );

    const purgeBtn = screen.getByRole("button", { name: "Purge Now" });
    expect(purgeBtn).toBeDisabled();

    const input = screen.getByPlaceholderText("PURGE");
    fireEvent.change(input, { target: { value: "PURGE" } });
    expect(purgeBtn).toBeEnabled();
    fireEvent.click(purgeBtn);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });
});
