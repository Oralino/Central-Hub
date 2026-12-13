// Markdown (COMPONENTS.md "Markdown", T-026): renders an agent's reply like Claude does:
// paragraphs, bold, lists, headings, inline code, code boxes, tables, quotes and links.
// Used by ChatView's Reply. Raw HTML in a reply is never rendered (react-markdown's default),
// and links open in the system browser through the opener plugin, never inside the app.
import ReactMarkdown, { defaultUrlTransform, type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { PreBlock } from "../files/MarkdownBlocks";

/** Opens http(s) and mailto links outside the app; anything else is ignored. */
function openLink(href: string | undefined) {
  if (!href || !/^(https?:|mailto:)/i.test(href)) return;
  if ("__TAURI_INTERNALS__" in window) void openUrl(href).catch(() => undefined);
  else window.open(href, "_blank", "noopener,noreferrer");
}

const components: Components = {
  p: ({ children }) => <p className="my-3 first:mt-0 last:mb-0">{children}</p>,
  strong: ({ children }) => <strong className="font-semibold text-text">{children}</strong>,
  a: ({ href, children }) => (
    <a
      href={href}
      title={href}
      onClick={(e) => {
        e.preventDefault();
        openLink(href);
      }}
      className="text-accent underline decoration-accent/40 underline-offset-2 hover:decoration-accent"
    >
      {children}
    </a>
  ),
  h1: ({ children }) => <h3 className="mt-5 mb-2 font-sans text-[18px] font-semibold first:mt-0">{children}</h3>,
  h2: ({ children }) => <h3 className="mt-5 mb-2 font-sans text-[16px] font-semibold first:mt-0">{children}</h3>,
  h3: ({ children }) => <h4 className="mt-4 mb-1.5 font-sans text-[15px] font-semibold first:mt-0">{children}</h4>,
  h4: ({ children }) => <h4 className="mt-4 mb-1.5 font-sans text-[14px] font-semibold first:mt-0">{children}</h4>,
  ul: ({ children }) => <ul className="my-3 list-disc space-y-1 pl-6 marker:text-text-muted">{children}</ul>,
  ol: ({ children }) => <ol className="my-3 list-decimal space-y-1 pl-6 marker:text-text-muted">{children}</ol>,
  li: ({ children }) => <li className="pl-1">{children}</li>,
  blockquote: ({ children }) => (
    <blockquote className="my-3 border-l-2 border-line-strong pl-4 text-text-secondary">{children}</blockquote>
  ),
  img: ({ src, alt }) =>
    // The app's content policy blocks pictures from the web, so one would show as a broken image.
    // A named link in its place says what it is and opens in the browser.
    src && /^https?:/i.test(src) ? (
      <a
        href={src}
        title={src}
        onClick={(e) => {
          e.preventDefault();
          openLink(src);
        }}
        className="my-3 block w-fit max-w-full truncate rounded-lg border border-line px-3 py-2 text-[13px] text-text-secondary underline underline-offset-2 hover:text-text"
      >
        {alt?.trim() || "Picture"} · image from the web, opens in your browser
      </a>
    ) : (
      <img
        src={src}
        alt={alt ?? ""}
        loading="lazy"
        className="my-3 max-h-80 max-w-full cursor-zoom-in rounded-lg border border-line object-contain"
      />
    ),
  hr: () => <hr className="my-5 border-line" />,
  pre: ({ children }) => (
    <PreBlock
      plain={(c) => (
        <pre className="my-3 overflow-x-auto rounded-lg border border-line bg-surface-sunk px-3.5 py-3 font-mono text-[12.5px] leading-[1.55] text-text">
          {c}
        </pre>
      )}
    >
      {children}
    </PreBlock>
  ),
  // Fenced code gets a language class or ends in a newline; everything else is inline code.
  code: ({ className, children }) => {
    const text = String(children ?? "");
    if (className?.startsWith("language-") || text.includes("\n")) return <code className="font-mono">{children}</code>;
    return (
      <code className="rounded-sm bg-surface-raised px-1.5 py-px font-mono text-[0.82em] text-text">{children}</code>
    );
  },
  table: ({ children }) => (
    <div className="my-3 overflow-x-auto">
      <table className="w-full border-collapse font-sans text-[13px]">{children}</table>
    </div>
  ),
  th: ({ children }) => (
    <th className="border-b border-line-strong px-2.5 py-1.5 text-left font-semibold text-text-secondary">
      {children}
    </th>
  ),
  td: ({ children }) => <td className="border-b border-line px-2.5 py-1.5 align-top">{children}</td>,
};

/** Pictures in a reply: inline images only load; a web address shows as a link and a local path cannot load here. */
function imageUrl(url: string): string {
  return /^data:image\/(png|jpe?g|gif|webp);/i.test(url) ? url : defaultUrlTransform(url);
}

export function Markdown({ text, className = "" }: { text: string; className?: string }) {
  return (
    <div data-markdown="" className={`min-w-0 break-words ${className}`}>
      <ReactMarkdown remarkPlugins={[remarkGfm]} components={components} urlTransform={imageUrl}>
        {text}
      </ReactMarkdown>
    </div>
  );
}
