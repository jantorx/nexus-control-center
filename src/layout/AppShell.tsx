import React from "react";
import { useApp } from "@/context/AppContext";
import { CommandPalette, ErrorBanner, RuntimeBanner } from "@/design-system";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";

export function AppShell({ children }: { children: React.ReactNode }) {
  const {
    isDesktopRuntime,
    bootstrapError,
    activeModule,
    commandPaletteOpen,
    setCommandPaletteOpen,
    navigate,
    setTheme,
    setAccent,
    toggleSidebar,
    triggerViewRefresh,
    dynamicSearchItems,
  } = useApp();

  const isFullBleedView = activeModule === "terminal";

  return (
    <div className="flex h-full w-full overflow-hidden bg-canvas text-ink-primary">
      <Sidebar />

      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <TopBar />

        {!isDesktopRuntime && <RuntimeBanner />}

        <main
          className={
            isFullBleedView
              ? "flex min-h-0 flex-1 flex-col overflow-hidden p-3 lg:p-4"
              : "min-h-0 flex-1 overflow-y-auto px-4 py-4 lg:px-6 lg:py-5"
          }
        >
          <div
            className={
              isFullBleedView
                ? "flex h-full min-h-0 flex-col"
                : "mx-auto w-full max-w-[1680px] space-y-5"
            }
          >
            {bootstrapError && (
              <ErrorBanner
                title="Backend Bootstrap Notice"
                message={bootstrapError}
              />
            )}
            {children}
          </div>
        </main>
      </div>

      <CommandPalette
        open={commandPaletteOpen}
        onClose={() => setCommandPaletteOpen(false)}
        onNavigate={(mod) => navigate(mod)}
        onSetTheme={(theme) => setTheme(theme)}
        onSetAccent={(accent) => setAccent(accent)}
        onToggleSidebar={toggleSidebar}
        onRefreshView={triggerViewRefresh}
        dynamicItems={dynamicSearchItems}
      />
    </div>
  );
}
