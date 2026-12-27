import { useEffect, type RefObject } from "react";

export function useViewShortcuts({
  searchRef,
  onRefresh,
}: {
  searchRef?: RefObject<HTMLInputElement>;
  onRefresh?: () => void;
}) {
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f" && searchRef?.current) {
        e.preventDefault();
        searchRef.current.focus();
        searchRef.current.select();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "r" && onRefresh) {
        e.preventDefault();
        onRefresh();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [searchRef, onRefresh]);
}
