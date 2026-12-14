// Stylesheets for files the artifacts export or draw outside the app (T-069, T-070). They
// leave the app, so they can't use its theme tokens: plain print-friendly colours instead.

/** A document exported as a web page or printed to PDF. */
export const DOCUMENT_CSS =
  "body{font:16px/1.7 Georgia,serif;max-width:46rem;margin:3rem auto;padding:0 1.5rem;color:#1b1b1f}h1,h2,h3,h4{font-family:system-ui,sans-serif;line-height:1.3}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:.4rem .6rem}pre{background:#f4f4f5;padding:.8rem;overflow:auto}";

/** A canvas exported as one page of screens. */
export const CANVAS_SHEET_CSS =
  "body{margin:24px;font:13px system-ui,sans-serif;background:#f4f4f5}.f{display:inline-block;vertical-align:top;margin:0 24px 24px 0}.f p{margin:0 0 6px;color:#52525b}iframe{border:1px solid #d4d4d8;border-radius:12px;background:#fff}";

/** Base styles for a canvas screen given as a bare HTML fragment. */
export const FRAME_CSS =
  'html,body{margin:0;height:100%}body{font:14px/1.45 system-ui,"Segoe UI",sans-serif;background:#fff;color:#111}';
