// A toolbar row that fits itself (T-096, mockup chat-box-a-shorten-proposal.html). The row starts
// with everything shown; names (folder, branch) shorten with "…" by CSS down to a floor
// (`--fit-floor`, 100px). If the row is still too wide, it takes one step at a time: fixed words
// get a shorter form, then labels turn into their icons, in the order the markup gives them.
//
// Markup contract, inside the row element:
//   data-fit-hide="N"   hidden from step N on.
//   data-fit-only="A-B" shown only from step A to step B (a shorter form of a label).
//   data-fit-btn        a button whose `.fit-name` label may collapse; the hook gives it its minimum width.
// The row gets `data-step` and `data-stepped` ("1" once any step is taken, which pins names at the
// floor so space freed by an icon is never handed back to a name).

import { useLayoutEffect, useRef } from "react";

/**
 * The steps of the chat box's two rows. Every control that takes part uses these names, so the
 * numbers in the markup can't drift from each other or from `max`.
 */
export const TOP_ROW = {
  max: 6,
  /** Usage loses the weekly share. */
  usageWeek: 1,
  /** Permission becomes one word. */
  permShort: 2,
  /** Usage is the dial only. */
  usageText: 3,
  /** Permission is its icon. */
  permIcon: 4,
  /** Branch is its icon (its dot stays). */
  branchIcon: 5,
  /** Folder is its icon. */
  folderIcon: 6,
} as const;
export const BOTTOM_ROW = {
  max: 2,
  /** The model loses its effort or source. */
  effort: 1,
  /** The model is an icon; the token count hides. */
  modelIcon: 2,
} as const;

/**
 * The first step at which the row fits, or `max` when even the last step does not.
 * `overflows(step)` applies the step and says whether the row is still too wide.
 */
export function firstFittingStep(max: number, overflows: (step: number) => boolean): number {
  let step = 0;
  while (step < max && overflows(step)) step++;
  return step;
}

/** Shows and hides the row's parts for `step`. */
export function applyStep(row: HTMLElement, step: number): void {
  row.dataset.step = String(step);
  row.dataset.stepped = step > 0 ? "1" : "0";
  row.querySelectorAll<HTMLElement>("[data-fit-hide]").forEach((el) => {
    el.style.display = step >= Number(el.dataset.fitHide) ? "none" : "";
  });
  row.querySelectorAll<HTMLElement>("[data-fit-only]").forEach((el) => {
    const [from, to] = (el.dataset.fitOnly ?? "").split("-").map(Number);
    el.style.display = step >= from && step <= to ? "" : "none";
  });
  // A name may shorten down to the floor, but a name that is already shorter keeps its own width:
  // its minimum is the smaller of the two. The button's minimum is that plus its icon, chevron and padding.
  // `--fit-floor` is in px (styles.css).
  const floor = parseFloat(getComputedStyle(row).getPropertyValue("--fit-floor")) || 100;
  row.querySelectorAll<HTMLElement>(".fit-name").forEach((label) => {
    const btn = label.closest<HTMLElement>("[data-fit-btn]");
    if (label.style.display === "none") {
      label.style.minWidth = "";
      if (btn) btn.style.minWidth = "";
      return;
    }
    label.style.minWidth = "0px";
    if (btn) btn.style.minWidth = "0px";
    const keep = Math.min(floor, label.scrollWidth);
    const chrome = btn ? btn.offsetWidth - label.offsetWidth : 0;
    label.style.minWidth = `${keep}px`;
    if (btn) btn.style.minWidth = `${keep + chrome}px`;
  });
}

/** Applies the smallest step at which the row's contents fit inside it. */
export function fitRow(row: HTMLElement, max: number): number {
  const step = firstFittingStep(max, (s) => {
    applyStep(row, s);
    return row.scrollWidth > row.clientWidth + 0.5;
  });
  applyStep(row, step);
  return step;
}

/**
 * Keeps a row fitted as its width, fonts or contents change. Attach the returned ref to the row.
 * `max` is the number of steps the row's markup defines.
 */
export function useFitRow<T extends HTMLElement>(max: number) {
  const ref = useRef<T | null>(null);
  useLayoutEffect(() => {
    const row = ref.current;
    if (!row) return;
    let alive = true;
    const run = () => {
      if (alive) fitRow(row, max);
    };
    run();
    const resize = new ResizeObserver(run);
    resize.observe(row);
    // A control changed its text (another branch, new usage): measure again before it is painted.
    const mutate = new MutationObserver(run);
    mutate.observe(row, { childList: true, subtree: true, characterData: true });
    // A font that arrives late (the mono face of a branch name) changes widths without any DOM change.
    void document.fonts?.ready.then(run);
    document.fonts?.addEventListener("loadingdone", run);
    return () => {
      alive = false;
      resize.disconnect();
      mutate.disconnect();
      document.fonts?.removeEventListener("loadingdone", run);
    };
  }, [max]);
  return ref;
}
