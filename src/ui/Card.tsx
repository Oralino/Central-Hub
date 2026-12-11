// Card: the one surface for a block of content (no nested cards, no shadow).
import type { HTMLAttributes } from "react";

export function Card({ className = "", ...rest }: HTMLAttributes<HTMLDivElement>) {
  return <div className={`rounded-lg border border-line bg-surface-card ${className}`} {...rest} />;
}
