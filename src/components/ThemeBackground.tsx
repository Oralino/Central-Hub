import { useEffect, useRef } from "react";
import type { CustomTheme } from "../settings/api";
import { useBackgroundUrl } from "../settings/useBackgroundUrl";

// The full-window media layer behind the app for a custom theme (T-030). App.tsx renders it
// once; styles.css turns the areas the theme chose see-through through the data-bg-* attributes
// and --bg-dim set on <html> here. Video loops muted, pauses while the window is hidden and
// stays on its first frame when the system asks for reduced motion.
export default function ThemeBackground({ theme }: { theme: CustomTheme | null }) {
  const bg = theme?.background ?? null;
  const url = useBackgroundUrl(bg?.file ?? null);
  const areas = theme?.areas;
  const shown = !!(url && theme && areas && (areas.chat || areas.sidebar || areas.panel));
  const videoRef = useRef<HTMLVideoElement>(null);

  // Marks <html> so CSS can make the chosen areas see-through; cleared when the layer goes.
  useEffect(() => {
    if (!shown || !theme) return;
    const root = document.documentElement;
    const flags = [
      ["data-bg-chat", theme.areas.chat],
      ["data-bg-sidebar", theme.areas.sidebar],
      ["data-bg-panel", theme.areas.panel],
    ] as const;
    for (const [attr, on] of flags) if (on) root.setAttribute(attr, "");
    root.style.setProperty("--bg-dim", String(Math.min(90, Math.max(0, theme.dim)) / 100));
    return () => {
      for (const [attr] of flags) root.removeAttribute(attr);
      root.style.removeProperty("--bg-dim");
    };
  }, [shown, theme]);

  // Video: plays only while the window is visible and reduced motion is off; both can change.
  useEffect(() => {
    const video = videoRef.current;
    if (!video || !shown) return;
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    const sync = () => {
      if (document.hidden || reduced.matches) video.pause();
      else void video.play().catch(() => {});
    };
    document.addEventListener("visibilitychange", sync);
    reduced.addEventListener("change", sync);
    video.addEventListener("loadeddata", sync);
    sync();
    return () => {
      document.removeEventListener("visibilitychange", sync);
      reduced.removeEventListener("change", sync);
      video.removeEventListener("loadeddata", sync);
    };
  }, [shown, url]);

  if (!shown || !url || !theme) return null;
  const blur = theme.blur;
  // Position and zoom (T-031); themes saved before it have none, so default to centred at 100%.
  const offsetX = theme.offsetX ?? 0;
  const offsetY = theme.offsetY ?? 0;
  // Slightly larger when blurred so the blurred edges don't show as a halo.
  const scale = ((theme.zoom ?? 100) / 100) * (blur > 0 ? 1.05 : 1);
  const mediaStyle = {
    filter: blur > 0 ? `blur(${blur}px)` : undefined,
    transform: offsetX || offsetY || scale !== 1 ? `translate(${offsetX}%, ${offsetY}%) scale(${scale})` : undefined,
  };
  return (
    <div aria-hidden="true" className="pointer-events-none fixed inset-0 z-0 overflow-hidden">
      {bg?.kind === "video" ? (
        <video
          ref={videoRef}
          src={url}
          muted
          loop
          playsInline
          preload="auto"
          className="size-full object-cover"
          style={mediaStyle}
        />
      ) : (
        <img src={url} alt="" className="size-full object-cover" style={mediaStyle} />
      )}
    </div>
  );
}
