import { useEffect, useRef } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { isTauriRuntime } from "@/lib/tauri";

export function useTauriEvent<T>(
  subscribe: (handler: (payload: T) => void) => Promise<UnlistenFn>,
  handler: (payload: T) => void,
  enabled = true,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    if (!enabled || !isTauriRuntime()) return;

    let active = true;
    let unlisten: UnlistenFn | null = null;

    subscribe((payload) => {
      if (active) {
        handlerRef.current(payload);
      }
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Ignore subscription failures outside desktop runtime
      });

    return () => {
      active = false;
      unlisten?.();
    };
  }, [subscribe, enabled]);
}
