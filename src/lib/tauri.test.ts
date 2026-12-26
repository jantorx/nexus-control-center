import { describe, expect, it } from "vitest";
import {
  NEXUS_EVENTS,
  NexusClientError,
  coreApi,
  isTauriRuntime,
  normalizeNexusError,
} from "./tauri";

describe("tauri IPC bridge", () => {
  it("normalizes structured NexusError payloads cleanly", () => {
    const err = normalizeNexusError({
      code: "POLICY_BLOCKED",
      message: "Cannot remove essential package",
      details: "systemd is protected",
      recoverable: false,
    });

    expect(err).toBeInstanceOf(NexusClientError);
    expect(err.code).toBe("POLICY_BLOCKED");
    expect(err.message).toBe("Cannot remove essential package");
    expect(err.details).toBe("systemd is protected");
    expect(err.recoverable).toBe(false);
  });

  it("normalizes JSON-serialized error strings", () => {
    const raw = JSON.stringify({
      code: "NOT_IMPLEMENTED",
      message: "Stub handler",
      details: null,
      recoverable: true,
    });
    const err = normalizeNexusError(raw);
    expect(err.code).toBe("NOT_IMPLEMENTED");
    expect(err.message).toBe("Stub handler");
  });

  it("never fabricates fake data outside the Tauri runtime", async () => {
    expect(isTauriRuntime()).toBe(false);
    await expect(coreApi.getAppBootstrap()).rejects.toMatchObject({
      code: "PERMISSION_DENIED",
    });
  });

  it("exposes stable event channel identifiers", () => {
    expect(NEXUS_EVENTS.METRICS_TICK).toBe("nexus://metrics-tick");
    expect(NEXUS_EVENTS.PKG_PROGRESS).toBe("nexus://pkg-progress");
    expect(NEXUS_EVENTS.TERMINAL_OUTPUT).toBe("nexus://terminal-output");
  });
});
