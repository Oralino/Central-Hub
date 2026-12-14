// ImageViewer (COMPONENTS.md "ImageViewer"): a picture from a reply shown large in a Dialog.
// Esc, the close button and a click outside close it.
import { Button } from "./Button";
import { Dialog } from "./Dialog";

export function ImageViewer({ src, alt, onClose }: { src: string | null; alt: string; onClose: () => void }) {
  return (
    <Dialog
      open={src !== null}
      onClose={onClose}
      title={alt || "Image"}
      size="lg"
      footer={
        <Button size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
      {src && (
        <img
          src={src}
          alt={alt}
          className="mx-auto max-h-[65vh] max-w-full rounded-lg border border-line object-contain"
        />
      )}
    </Dialog>
  );
}
