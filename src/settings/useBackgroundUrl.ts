// Resolves a theme background file name to the URL the webview loads it from (T-030).
// Used by ThemeBackground (the full-window layer) and the theme editor's previews.
import { useEffect, useState } from "react";
import { api } from "./client";

export function useBackgroundUrl(file: string | null): string | null {
  const [resolved, setResolved] = useState<{ file: string; url: string } | null>(null);
  useEffect(() => {
    if (!file) return;
    let alive = true;
    api
      .themeBackgroundUrl(file)
      .then((url) => alive && setResolved({ file, url }))
      .catch(() => alive && setResolved(null));
    return () => {
      alive = false;
    };
  }, [file]);
  return file && resolved?.file === file ? resolved.url : null;
}
