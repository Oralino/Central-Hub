import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "./client";
import { DEFAULT_TEXT, type ChatWidth, type LineSpacing, type TextSettings } from "./api";
import { UserBubble } from "../components/chat/ChatTranscript";
import { REPLY_FONT_PX, WIDTH_PX, charsPerLine } from "./chatWidth";
import {
  MAX_CHAT_BRIGHTNESS,
  MAX_TEXT_SIZE,
  MIN_CHAT_BRIGHTNESS,
  MIN_TEXT_SIZE,
  SYSTEM_PREFIX,
  TEXT_TINTS,
  chatFontStack,
  codeFontStack,
  fontLabel,
  isDefaultText,
  isHexColor,
} from "./textStyle";
import { Button, Icon, Markdown, Menu, MenuGroup, MenuItem, MenuNote, Segmented, Slider, inputClass } from "../ui";

// Settings > Appearance > Text (T-089, mockup scene 6): size, chat font, code font, line spacing, chat
// width, a live preview and Reset. Every change shows at once (the page applies it) and is saved.

const PREVIEW = `The signature check now reads the raw body first.

| File | Lines |
|---|--:|
| webhooks.ts | 212 |

\`\`\`ts
const raw = await req.arrayBuffer();
\`\`\``;

const CHAT_PRESETS: { value: string; label: string; note: string }[] = [
  { value: "default", label: "Default", note: "Newsreader for replies" },
  { value: "geist", label: "Geist", note: "The app's own font" },
  { value: "serif", label: "Serif", note: "Newsreader, then Georgia" },
  {
    value: "dyslexia",
    label: "Dyslexia-friendly",
    note: "OpenDyslexic, Lexend or Atkinson if installed, else Verdana",
  },
];
const CODE_PRESETS: { value: string; label: string; note: string }[] = [
  { value: "geist-mono", label: "Geist Mono", note: "The app's own font" },
];
const MONO_NAME = /mono|consol|courier|code|cascadia|lucida console|fira|jetbrains|hack|menlo|terminal/i;

/** A setting's name and its control. On a phone a control that leaves the text too little room goes below it. */
function Row({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-line py-3 first:pt-0 max-sm:flex-wrap max-sm:gap-y-2">
      <div className="min-w-0 max-sm:flex-1 max-sm:basis-36">
        <div className="text-[13px] text-text">{title}</div>
        {hint && <div className="text-[11px] text-text-muted">{hint}</div>}
      </div>
      <div className="max-w-full shrink-0">{children}</div>
    </div>
  );
}

function FontPicker({
  kind,
  value,
  fonts,
  onChange,
}: {
  kind: "chat" | "code";
  value: string;
  fonts: string[] | null;
  onChange: (v: string) => void;
}) {
  const [query, setQuery] = useState("");
  const presets = kind === "chat" ? CHAT_PRESETS : CODE_PRESETS;
  const q = query.trim().toLowerCase();
  const { mono, other } = useMemo(() => {
    const all = (fonts ?? []).filter((f) => !q || f.toLowerCase().includes(q));
    return {
      mono: kind === "code" ? all.filter((f) => MONO_NAME.test(f)) : [],
      other: kind === "code" ? all.filter((f) => !MONO_NAME.test(f)) : all,
    };
  }, [fonts, q, kind]);
  const shownPresets = presets.filter((p) => !q || p.label.toLowerCase().includes(q));
  const stackFor = (v: string) => (kind === "chat" ? chatFontStack(v) : codeFontStack(v));
  const item = (v: string, label: string, note?: string) => (
    <MenuItem
      key={v}
      checked={value === v}
      description={note}
      onSelect={() => {
        onChange(v);
        setQuery("");
      }}
    >
      <span style={{ fontFamily: stackFor(v) ?? undefined }}>{label}</span>
    </MenuItem>
  );
  const sys = (f: string) => item(`${SYSTEM_PREFIX}${f}`, f);
  return (
    <Menu
      label={kind === "chat" ? "Chat font" : "Code font"}
      placement="bottom-end"
      width={288}
      onOpen={() => setQuery("")}
      trigger={(trigger) => (
        <Button {...trigger} size="sm" className="w-44 justify-between">
          <span className="truncate">{fontLabel(value, kind)}</span>
          <Icon name="chev-d" size={12} className="shrink-0 text-text-muted" />
        </Button>
      )}
    >
      <div className="p-1 pb-1.5">
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search installed fonts"
          aria-label="Search fonts"
          className={inputClass({ size: "sm" })}
          onKeyDown={(e) => (e.key === "Home" || e.key === "End") && e.stopPropagation()}
        />
      </div>
      {shownPresets.map((p) => item(p.value, p.label, p.note))}
      {fonts === null ? (
        <MenuNote>Reading installed fonts…</MenuNote>
      ) : (
        <>
          {mono.length > 0 && <MenuGroup label="Monospace on this PC">{mono.slice(0, 60).map(sys)}</MenuGroup>}
          {other.length > 0 && (
            <MenuGroup label="Installed on this PC">
              {other.slice(0, 120).map(sys)}
              {other.length > 120 && <MenuNote>{other.length - 120} more. Search to narrow.</MenuNote>}
            </MenuGroup>
          )}
          {mono.length + other.length + shownPresets.length === 0 && <MenuNote>No font matches "{query}".</MenuNote>}
        </>
      )}
    </Menu>
  );
}

export function TextSettingsPage({
  text,
  onLive,
  onCommit,
}: {
  text: TextSettings;
  /** Shows a change on screen without saving it (slider drag). */
  onLive: (patch: Partial<TextSettings>) => void;
  /** Saves a change. */
  onCommit: (patch: Partial<TextSettings>) => void;
}) {
  const [fonts, setFonts] = useState<string[] | null>(null);
  useEffect(() => {
    let alive = true;
    api
      .listSystemFonts()
      .then((f) => alive && setFonts(f))
      .catch(() => alive && setFonts([]));
    return () => {
      alive = false;
    };
  }, []);

  return (
    <div className="space-y-4">
      <div className="rounded-lg border border-line bg-surface-card px-3.5 py-3">
        <Row title="Text size" hint="Chat, and what you open in the side panel">
          <div className="flex w-64 items-center gap-3 max-sm:w-screen max-sm:max-w-full">
            <Slider
              aria-label="Text size"
              min={MIN_TEXT_SIZE}
              max={MAX_TEXT_SIZE}
              value={text.size}
              onChange={(size) => onLive({ size })}
              onCommit={(size) => onCommit({ size })}
            />
            <span className="w-11 shrink-0 text-right font-mono text-[12px] text-text-secondary tabular-nums">
              {text.size} px
            </span>
          </div>
        </Row>
        <Row title="Chat font" hint="Messages, tables and documents">
          <FontPicker kind="chat" value={text.chatFont} fonts={fonts} onChange={(chatFont) => onCommit({ chatFont })} />
        </Row>
        <Row title="Code font" hint="Code, terminal and diffs">
          <FontPicker kind="code" value={text.codeFont} fonts={fonts} onChange={(codeFont) => onCommit({ codeFont })} />
        </Row>
        <Row
          title="Text colour"
          hint="Chat messages, tool lines and labels. A custom colour is the same in every theme; the tints follow the theme"
        >
          <ColourPicker
            value={text.chatColor}
            onLive={(chatColor) => onLive({ chatColor })}
            onCommit={(chatColor) => onCommit({ chatColor })}
          />
        </Row>
        <Row title="Text brightness" hint="Below 100 is dimmer, above is stronger">
          <div className="flex w-64 items-center gap-3 max-sm:w-screen max-sm:max-w-full">
            <Slider
              aria-label="Text brightness"
              min={MIN_CHAT_BRIGHTNESS}
              max={MAX_CHAT_BRIGHTNESS}
              step={5}
              value={text.chatBrightness}
              onChange={(chatBrightness) => onLive({ chatBrightness })}
              onCommit={(chatBrightness) => onCommit({ chatBrightness })}
            />
            <span className="w-11 shrink-0 text-right font-mono text-[12px] text-text-secondary tabular-nums">
              {text.chatBrightness}%
            </span>
          </div>
        </Row>
        <Row title="Line spacing" hint="Messages and documents">
          <Segmented<LineSpacing>
            size="sm"
            aria-label="Line spacing"
            value={text.lineSpacing}
            onChange={(lineSpacing) => onCommit({ lineSpacing })}
            options={[
              { value: "tight", label: "Tight" },
              { value: "normal", label: "Normal" },
              { value: "roomy", label: "Roomy" },
            ]}
          />
        </Row>
        <Row title="Chat width" hint="Messages and the message box">
          <Segmented<ChatWidth>
            size="sm"
            aria-label="Chat width"
            value={text.chatWidth}
            onChange={(chatWidth) => onCommit({ chatWidth })}
            options={[
              { value: "narrow", label: "Narrow" },
              { value: "comfortable", label: "Comfortable" },
              { value: "wide", label: "Wide" },
              { value: "full", label: "Full" },
            ]}
          />
        </Row>
        <div className="flex items-center justify-between gap-4 pt-3 max-sm:flex-col max-sm:items-start">
          <p className="text-[11px] leading-relaxed text-text-muted">
            Fonts offered: the app's own (Geist, Geist Mono) plus every font installed on this PC, with a search box.
            Reading-friendly options: Serif and Dyslexia-friendly (uses OpenDyslexic, Lexend or Atkinson Hyperlegible
            when installed).
          </p>
          <Button size="sm" disabled={isDefaultText(text)} onClick={() => onCommit({ ...DEFAULT_TEXT })}>
            Reset to default
          </Button>
        </div>
      </div>
      <div className="rounded-lg border border-line bg-surface-card p-4">
        <p className="pb-2 text-[11px] text-text-muted">Preview</p>
        <WidthSketch text={text} />
        <div className="hub-chat-text flex flex-col gap-4">
          <UserBubble text="Does the signature check still fail?" />
          <Markdown text={PREVIEW} className="hub-leading font-voice text-[16px] text-text" />
        </div>
      </div>
    </div>
  );
}

/** The chat area the sketch stands for, in px: wide enough to tell Wide from Full. */
const SKETCH_AREA_PX = 1200;
const SKETCH_SAMPLE = "The signature check now reads the raw body first, so a changed header can no longer break it.";

/** Chat width drawn to scale (T-218), for the preview of `TextSettingsPage`: the Settings window is
 * narrower than most of the widths, so the sample text below can't show them. */
function WidthSketch({ text }: { text: TextSettings }) {
  const sample = useRef<HTMLSpanElement>(null);
  const [charPx, setCharPx] = useState(0);
  // Measured, as every font has its own letter width; again when the font changes or its file arrives.
  useEffect(() => {
    const el = sample.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setCharPx(el.offsetWidth / SKETCH_SAMPLE.length));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const px = WIDTH_PX[text.chatWidth];
  const chars = charsPerLine(text.chatWidth, text.size, charPx);
  return (
    <div className="relative mb-4 overflow-hidden">
      <span
        ref={sample}
        aria-hidden="true"
        className="invisible absolute font-voice whitespace-nowrap"
        style={{ fontSize: REPLY_FONT_PX, fontFamily: chatFontStack(text.chatFont) ?? undefined }}
      >
        {SKETCH_SAMPLE}
      </span>
      <div aria-hidden="true" className="flex h-10 justify-center rounded-md border border-line bg-surface-sunk">
        <div
          className="border-x border-line-strong bg-surface-raised"
          style={{ width: px === null ? "100%" : `${(px / SKETCH_AREA_PX) * 100}%` }}
        />
      </div>
      <p className="pt-1.5 text-center text-[12px] text-text-secondary tabular-nums">
        {px === null
          ? "As wide as the chat area"
          : `Up to ${px} px wide${chars === null ? "" : `, about ${chars} characters per line`}`}
      </p>
    </div>
  );
}

/** Swatches for the tints, and a native colour box for any other colour. */
function ColourPicker({
  value,
  onLive,
  onCommit,
}: {
  value: string;
  onLive: (v: string) => void;
  onCommit: (v: string) => void;
}) {
  const custom = isHexColor(value);
  const input = useRef<HTMLInputElement>(null);
  const valueRef = useRef(value);
  valueRef.current = value;
  const commitRef = useRef(onCommit);
  commitRef.current = onCommit;
  // The native `change` event fires when the picker closes with a colour, so cancelling it or only
  // tabbing past it saves nothing; dragging in the picker shows live through `onChange`.
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const done = () => {
      if (el.value !== valueRef.current) commitRef.current(el.value);
    };
    el.addEventListener("change", done);
    return () => el.removeEventListener("change", done);
  }, []);
  return (
    <div role="radiogroup" aria-label="Text colour" className="flex items-center gap-2">
      {TEXT_TINTS.map((t) => (
        <button
          key={t.id}
          type="button"
          role="radio"
          aria-checked={value === t.id}
          aria-label={t.label}
          title={t.label}
          data-phone="small"
          onClick={() => onCommit(t.id)}
          style={t.swatch ? { backgroundColor: t.swatch } : undefined}
          className={`size-7 shrink-0 rounded-full border-2 max-sm:size-9 ${t.swatch ? "" : "bg-text"} ${
            value === t.id ? "border-text" : "border-line-strong hover:border-text-muted"
          }`}
        />
      ))}
      <label
        title="Pick any colour"
        className={`relative size-7 shrink-0 cursor-pointer overflow-hidden rounded-full border-2 max-sm:size-9 ${
          custom ? "border-text" : "border-line-strong hover:border-text-muted"
        }`}
      >
        <input
          type="color"
          aria-label="Custom text colour"
          value={custom ? value : "#cccccc"}
          ref={input}
          onChange={(e) => onLive(e.target.value)}
          className="absolute -inset-2 size-11 cursor-pointer border-0 bg-transparent p-0"
        />
      </label>
    </div>
  );
}
