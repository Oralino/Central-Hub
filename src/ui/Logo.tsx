// The "Orbit" mark (brain/design/brand/logo/, BRAND.md "Logo"): a core inside a ring with one
// signal-blue satellite masking a gap in the ring. Ink follows the theme through currentColor.
import { useId } from "react";

export function LogoMark({ size = 20, className = "" }: { size?: number; className?: string }) {
  const id = useId();
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      fill="none"
      aria-hidden="true"
      className={`text-text ${className}`}
    >
      <defs>
        <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
          <rect width="64" height="64" fill="white" />
          <circle cx="46.1" cy="17.9" r="10.5" fill="black" />
        </mask>
      </defs>
      <circle cx="32" cy="32" r="20" stroke="currentColor" strokeWidth="4.5" mask={`url(#${id})`} />
      <circle cx="32" cy="32" r="8" fill="currentColor" />
      <circle cx="46.1" cy="17.9" r="7" fill="var(--accent)" />
    </svg>
  );
}

export function Wordmark() {
  return (
    <span className="inline-flex items-center gap-2.5">
      <LogoMark size={22} />
      <span className="text-[14px] font-semibold tracking-[-.01em] text-text">Central Hub</span>
    </span>
  );
}
