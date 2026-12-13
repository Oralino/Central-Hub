// Attachments in the composer (T-089). Claude Code is started with the prompt as text, so a
// file cannot travel inside the message: it is saved under `.hub-attachments/` in the chat's
// folder and the message names its path, which Claude Code reads with its own file tools.
import { composerApi } from "../../chats/composerApi";

export const MAX_ATTACHMENTS = 8;
/** Longest side of an image after shrinking. */
export const MAX_IMAGE_SIDE = 1600;
/** Largest file accepted before saving. */
export const MAX_FILE_BYTES = 25 * 1024 * 1024;
/** An image at or under this size and side is sent as it is. */
const KEEP_IMAGE_BYTES = 1024 * 1024;

export interface Attachment {
  id: string;
  name: string;
  kind: "image" | "file";
  state: "busy" | "ready" | "error";
  error?: string;
  /** Path relative to the chat folder, once saved. */
  path?: string;
  bytes?: number;
  /** Size before shrinking, when the image was made smaller. */
  originalBytes?: number;
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

export const isImage = (f: { type: string }) => /^image\/(png|jpeg|webp|gif)$/.test(f.type);

function hasTransparency(ctx: CanvasRenderingContext2D, w: number, h: number): boolean {
  const data = ctx.getImageData(0, 0, w, h).data;
  // Every 7th pixel is enough to spot a transparent background.
  for (let i = 3; i < data.length; i += 28) if (data[i] < 250) return true;
  return false;
}

/** Makes an image's longest side at most `MAX_IMAGE_SIDE`. Screenshots become JPEG unless they
 * have transparency. Animated GIFs and images that are already small are kept as they are. */
export async function shrinkImage(file: File): Promise<{ blob: Blob; name: string; shrunk: boolean }> {
  if (file.type === "image/gif") return { blob: file, name: file.name, shrunk: false };
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(1, MAX_IMAGE_SIDE / Math.max(bitmap.width, bitmap.height));
    if (scale === 1 && file.size <= KEEP_IMAGE_BYTES) return { blob: file, name: file.name, shrunk: false };
    const w = Math.max(1, Math.round(bitmap.width * scale));
    const h = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return { blob: file, name: file.name, shrunk: false };
    ctx.drawImage(bitmap, 0, 0, w, h);
    const keepPng = file.type === "image/png" && hasTransparency(ctx, w, h);
    if (!keepPng) {
      // JPEG has no alpha: paint on white first so a transparent corner doesn't turn black.
      const flat = document.createElement("canvas");
      flat.width = w;
      flat.height = h;
      const fctx = flat.getContext("2d");
      if (fctx) {
        fctx.fillStyle = "#ffffff";
        fctx.fillRect(0, 0, w, h);
        fctx.drawImage(canvas, 0, 0);
        const jpeg = await new Promise<Blob | null>((res) => flat.toBlob(res, "image/jpeg", 0.85));
        if (jpeg && (scale < 1 || jpeg.size < file.size)) {
          return { blob: jpeg, name: file.name.replace(/\.[A-Za-z0-9]+$/, "") + ".jpg", shrunk: true };
        }
      }
    }
    const png = await new Promise<Blob | null>((res) => canvas.toBlob(res, "image/png"));
    if (png && (scale < 1 || png.size < file.size)) return { blob: png, name: file.name, shrunk: true };
    return { blob: file, name: file.name, shrunk: false };
  } finally {
    bitmap.close();
  }
}

let counter = 0;
export const newAttachmentId = () => `att-${Date.now()}-${++counter}`;

/** Prepares one file (shrinks an image) and saves it in the chat folder. */
export async function prepareAttachment(file: File, folder: string): Promise<Partial<Attachment>> {
  if (file.size > MAX_FILE_BYTES) return { state: "error", error: "Larger than 25 MB" };
  if (file.size === 0) return { state: "error", error: "Empty file" };
  let blob: Blob = file;
  let name = file.name;
  let shrunk = false;
  if (isImage(file)) {
    try {
      ({ blob, name, shrunk } = await shrinkImage(file));
    } catch {
      /* the browser could not decode it: send it as it is */
    }
  }
  const saved = await composerApi.saveAttachment(folder, name, new Uint8Array(await blob.arrayBuffer()));
  return {
    state: "ready",
    path: saved.path,
    name,
    bytes: saved.bytes,
    originalBytes: shrunk && blob.size < file.size ? file.size : undefined,
  };
}

/** The message with the saved files listed under it. */
export function withAttachments(text: string, list: Attachment[]): string {
  const paths = list.filter((a) => a.state === "ready" && a.path).map((a) => `- ${a.path}`);
  if (paths.length === 0) return text;
  return `${text}\n\nAttached files (saved in this chat's folder, open them with your file tools):\n${paths.join("\n")}`;
}
