// A toolbar row that fits itself (T-096): see fitRow.ts for the steps and the data-fit-* markup.
import type { ReactNode } from "react";
import { useFitRow } from "./fitRow";

export function FitRow({ max, className, children }: { max: number; className: string; children: ReactNode }) {
  const ref = useFitRow<HTMLDivElement>(max);
  return (
    <div ref={ref} className={className}>
      {children}
    </div>
  );
}
