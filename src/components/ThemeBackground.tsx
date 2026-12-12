import { useEffect, useRef } from "react";
import type { CustomTheme } from "../settings/api";
import { useBackgroundUrl } from "../settings/useBackgroundUrl";

// The media layer behind the app for a custom theme (T-030, T-051). App.tsx renders it once;
// styles.css turns checked areas see-through via data-bg-* and applies per-panel box opacity via
// --bg-*-box. When only Sidebar or only Side panel is checked, the layer locks to that panel's
// own box so resizing the app window does not scale or shift the artwork.
export default function ThemeBackground({
  theme,
  sidebarWidth = 240,
}: {
  theme: CustomTheme | null;
  sidebarWidth?: number;
}) {
  const bg = theme?.background ?? null;
  const url = useBackgroundUrl(bg?.file ?? null);
  const areas = theme?.areas;
  const shown = !!(url && theme && areas && (areas.chat || areas.sidebar || areas.panel));
  const videoRef = useRef<HTMLVideoElement>(null);

  // Marks <html> so CSS can make the chosen areas see-through and apply box opacities; cleared on unmount.
  useEffect(() => {
    if (!shown || !theme) return;
    const root = document.documentElement;
    const sidebarBox = Math.min(100, Math.max(0, theme.sidebarOpacity ?? 0));
    const chatBox = Math.min(100, Math.max(0, theme.chatOpacity ?? 100));
    const panelBox = Math.min(100, Math.max(0, theme.panelOpacity ?? 100));
    const flags = [
      ["data-bg-chat", theme.areas.chat],
      ["data-bg-sidebar", theme.areas.sidebar],
      ["data-bg-panel", theme.areas.panel],
      ["data-bg-sidebar-box", theme.areas.sidebar && sidebarBox > 0],
    ] as const;
    for (const [attr, on] of flags) {
      if (on) root.setAttribute(attr, "");
      else root.removeAttribute(attr);
    }
    root.style.setProperty("--bg-dim", String(Math.min(90, Math.max(0, theme.dim)) / 100));
    root.style.setProperty("--bg-sidebar-box", `${sidebarBox}%`);
    root.style.setProperty("--bg-chat-box", `${chatBox}%`);
    root.style.setProperty("--bg-panel-box", `${panelBox}%`);
    return () => {
      for (const [attr] of flags) root.removeAttribute(attr);
      root.style.removeProperty("--bg-dim");
      root.style.removeProperty("--bg-sidebar-box");
      root.style.removeProperty("--bg-chat-box");
      root.style.removeProperty("--bg-panel-box");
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

  if (!shown || !url || !theme || !areas) return null;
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
  const sidebarOnly = areas.sidebar && !areas.chat && !areas.panel;
  const panelOnly = areas.panel && !areas.chat && !areas.sidebar;
  const boxStyle = sidebarOnly
    ? { left: 0, top: 0, bottom: 0, width: sidebarWidth }
    : panelOnly
      ? { right: 0, top: 0, bottom: 0, width: 300 }
      : undefined;

  return (
    <div
      aria-hidden="true"
      data-theme-bg-box
      style={boxStyle}
      className={`pointer-events-none fixed z-0 overflow-hidden ${boxStyle ? "" : "inset-0"}`}
    >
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
