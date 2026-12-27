import { describe, expect, it } from "vitest";
import {
  formatBytes,
  formatBytesSigned,
  formatCommandArgv,
  formatDurationMs,
  formatFrequency,
  formatPercent,
  formatRate,
  formatTemperature,
  formatUptime,
  getMonogram,
} from "./format";

describe("format helpers", () => {
  it("formats IEC and SI byte counts honestly including null/undefined", () => {
    expect(formatBytes(null)).toBe("—");
    expect(formatBytes(undefined)).toBe("—");
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.00 KiB");
    expect(formatBytes(1536 * 1024)).toBe("1.50 MiB");
    expect(formatBytes(1500, "si")).toBe("1.50 KB");
    expect(formatBytesSigned(412 * 1024 * 1024)).toBe("+412 MiB");
    expect(formatBytesSigned(-2048)).toBe("-2.00 KiB");
  });

  it("formats throughput rates cleanly", () => {
    expect(formatRate(null)).toBe("—");
    expect(formatRate(0)).toBe("0 B/s");
    expect(formatRate(12_500_000)).toBe("12.5 MB/s");
  });

  it("formats temperatures in Celsius and Fahrenheit with honest null fallback", () => {
    expect(formatTemperature(null)).toBe("—");
    expect(formatTemperature(62.4, "celsius")).toBe("62.4°C");
    expect(formatTemperature(0, "fahrenheit")).toBe("32.0°F");
    expect(formatTemperature(100, "fahrenheit")).toBe("212.0°F");
  });

  it("formats CPU frequencies, uptime, percentages, and durations", () => {
    expect(formatFrequency(null)).toBe("—");
    expect(formatFrequency(800)).toBe("800 MHz");
    expect(formatFrequency(3450)).toBe("3.45 GHz");

    expect(formatUptime(null)).toBe("—");
    expect(formatUptime(45)).toBe("45s");
    expect(formatUptime(3665)).toBe("1h 1m");
    expect(formatUptime(90061)).toBe("1d 1h 1m");

    expect(formatPercent(null)).toBe("—");
    expect(formatPercent(42.36, 1)).toBe("42.4%");

    expect(formatDurationMs(240)).toBe("240 ms");
    expect(formatDurationMs(3450)).toBe("3.5 s");
  });

  it("safely formats argv arrays for command previews and extracts monograms", () => {
    expect(
      formatCommandArgv(["pkexec", "pacman", "-Rns", "--noconfirm", "vlc"]),
    ).toBe("pkexec pacman -Rns --noconfirm vlc");
    expect(
      formatCommandArgv(["rm", "-rf", "/home/user/My App/cache"]),
    ).toBe("rm -rf '/home/user/My App/cache'");
    expect(getMonogram("Visual Studio Code")).toBe("VS");
    expect(getMonogram("Firefox")).toBe("FI");
  });
});
