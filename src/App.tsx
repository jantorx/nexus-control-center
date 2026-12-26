import { useEffect, useState } from "react";
import { coreApi, isTauriRuntime, normalizeNexusError } from "@/lib/tauri";
import type { AppBootstrapInfo } from "@/types";

export function App() {
  const [bootstrap, setBootstrap] = useState<AppBootstrapInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) {
      setError("Desktop runtime not detected. Launch via Tauri to connect to Linux subsystems.");
      return;
    }

    let cancelled = false;
    coreApi
      .getAppBootstrap()
      .then((info) => {
        if (!cancelled) {
          setBootstrap(info);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          const normalized = normalizeNexusError(err);
          setError(`${normalized.code}: ${normalized.message}`);
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="flex h-full w-full items-center justify-center bg-canvas p-8 text-text-primary">
      <section className="w-full max-w-lg rounded-panel border border-border bg-surface p-6">
        <div className="flex items-center justify-between border-b border-border-subtle pb-4">
          <div>
            <h1 className="text-base font-semibold tracking-tight text-text-primary">
              NEXUS
            </h1>
            <p className="text-xs text-text-secondary">
              Linux Control Center · Foundation Shell
            </p>
          </div>
          <span className="rounded-control border border-border bg-elevated px-2 py-0.5 font-mono text-xs text-text-secondary tabular-nums">
            {bootstrap?.version ?? "0.1.0"}
          </span>
        </div>

        <div className="mt-4 space-y-2 text-xs text-text-secondary">
          {bootstrap ? (
            <p>
              Connected to <span className="font-mono text-text-primary">{bootstrap.identifier}</span>
            </p>
          ) : error ? (
            <p className="rounded-control border border-border bg-elevated p-3 font-mono text-text-secondary">
              {error}
            </p>
          ) : (
            <p>Connecting to NEXUS Rust backend…</p>
          )}
        </div>
      </section>
    </main>
  );
}

export default App;
