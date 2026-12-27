import { useEffect, useState } from "react";
import { coreApi, isTauriRuntime } from "@/lib/tauri";
import type { MonitoringState, PollingMode } from "@/types";

export interface UseVisibilityMonitoringOptions {
  activeModule: string;
  pauseWhenHidden: boolean;
  onStateUpdate?: (state: MonitoringState) => void;
}

export function useVisibilityMonitoring({
  activeModule,
  pauseWhenHidden,
  onStateUpdate,
}: UseVisibilityMonitoringOptions): {
  isPageVisible: boolean;
  isWindowFocused: boolean;
  desiredMode: PollingMode;
} {
  const [isPageVisible, setIsPageVisible] = useState<boolean>(() =>
    typeof document !== "undefined" ? document.visibilityState !== "hidden" : true,
  );
  const [isWindowFocused, setIsWindowFocused] = useState<boolean>(() =>
    typeof document !== "undefined" ? document.hasFocus() : true,
  );

  useEffect(() => {
    const onVisibilityChange = () => {
      setIsPageVisible(document.visibilityState !== "hidden");
    };
    const onFocus = () => setIsWindowFocused(true);
    const onBlur = () => setIsWindowFocused(false);

    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);

    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const desiredMode: PollingMode = !isPageVisible
    ? pauseWhenHidden
      ? "paused"
      : "background"
    : !isWindowFocused
      ? "background"
      : "active";

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let cancelled = false;

    coreApi
      .setMonitoringMode(desiredMode, activeModule)
      .then((state) => {
        if (!cancelled) {
          onStateUpdate?.(state);
        }
      })
      .catch(() => {
        // Non-fatal: backend may still be initializing
      });

    return () => {
      cancelled = true;
    };
  }, [desiredMode, activeModule, onStateUpdate]);

  return { isPageVisible, isWindowFocused, desiredMode };
}
