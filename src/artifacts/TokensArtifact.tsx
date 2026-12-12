// Design system artifact (T-070): a design-token file (W3C/Style Dictionary JSON, a token
// list, or CSS custom properties; see tokens.ts) as colour swatches with contrast checks,
// type samples, spacing and radius scales, shadows, and sample components drawn with the
// tokens, per mode (light, dark, ...). Tokens changed since the previous version are marked.
// Export as CSS variables, W3C JSON or a Tailwind @theme. The swatches and samples use the
// file's own values; only the frame around them uses the app's tokens.
import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { Badge, Button, Icon, Menu, MenuButton, MenuItem, Segmented, useToast } from "../ui";
import { api } from "./client";
import { BodyState, SubHeader, VersionPicker, useArtifactExport } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { addVersion, baseName, openArtifact, refreshArtifact, takePendingSource, type FileSpec } from "./store";
import {
  contrast,
  parseTokens,
  pick,
  resolveSet,
  toCss,
  toDtcg,
  toTailwind,
  type Token,
  type TokenSet,
  type TokenType,
} from "./tokens";

type Section = "colours" | "type" | "scale" | "shadows" | "components" | "other" | "rules";

const SECTIONS: { id: Section; label: string; types: TokenType[] }[] = [
  { id: "colours", label: "Colours", types: ["color"] },
  { id: "type", label: "Typography", types: ["font", "size", "weight"] },
  { id: "scale", label: "Spacing & radius", types: ["space", "radius"] },
  { id: "shadows", label: "Shadows", types: ["shadow"] },
  { id: "components", label: "Components", types: [] },
  { id: "other", label: "Other", types: ["other"] },
  { id: "rules", label: "Usage rules", types: [] },
];

const CHECK_TEXT = { success: "text-success", warning: "text-warning", danger: "text-danger" } as const;

const px = (v: string | undefined): number | null => {
  if (!v) return null;
  const m = /^(-?[\d.]+)(px|rem|em)?$/.exec(v.trim());
  if (!m) return null;
  return parseFloat(m[1]) * (m[2] === "rem" || m[2] === "em" ? 16 : 1);
};

function safeParse(text: string | undefined, path: string): TokenSet | null {
  if (text === undefined) return null;
  try {
    return parseTokens(text, path);
  } catch {
    return null;
  }
}

function Heading({ id, children, right }: { id: string; children: ReactNode; right?: ReactNode }) {
  return (
    <div id={id} className="flex scroll-mt-3 items-baseline justify-between pb-3">
      <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">{children}</h3>
      {right}
    </div>
  );
}

export default function TokensArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [mode, setMode] = useState<string | null>(null);
  const [viewing, setViewing] = useState<number | null>(null);
  const [section, setSection] = useState<Section>("colours");
  const scroller = useRef<HTMLDivElement>(null);

  const firstRev = useRef(artifact.rev);
  useEffect(() => {
    let alive = true;
    const source = artifact.rev === firstRev.current ? "opened" : takePendingSource(artifact.id);
    api.readFile(spec.root, spec.path).then(
      (f) => {
        if (!alive) return;
        if (f.text === null)
          return setError(f.tooLarge ? "This file is too large to show here." : "This file isn't text.");
        setText(f.text);
        setError(null);
        addVersion(artifact.id, f.text, source);
      },
      (e) => alive && setError(String(e)),
    );
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path]);

  const versions = artifact.versions;
  const latestN = versions[versions.length - 1]?.n ?? 0;
  const shownN = viewing ?? latestN;
  const shown = viewing !== null ? versions.find((v) => v.n === viewing)?.text : (text ?? undefined);
  const previous = versions.find((v) => v.n === shownN - 1)?.text;

  const parsed = useMemo(() => {
    if (shown === undefined) return null;
    try {
      return { set: parseTokens(shown, spec.path), error: null };
    } catch (e) {
      return { set: null, error: e instanceof Error ? e.message : String(e) };
    }
  }, [shown, spec.path]);
  const set = parsed?.set ?? null;
  const activeMode =
    set && mode && set.modes.includes(mode)
      ? mode
      : (set?.modes.find((m) => m === "dark") ?? set?.modes[0] ?? "default");
  const values = useMemo(() => (set ? resolveSet(set, activeMode) : new Map<string, string>()), [set, activeMode]);

  // Tokens whose value changed (or that are new) since the previous version.
  const changed = useMemo(() => {
    const prev = safeParse(previous, spec.path);
    if (!set || !prev) return new Set<string>();
    const before = new Map(prev.tokens.map((t) => [t.name, JSON.stringify(t.values)]));
    return new Set(set.tokens.filter((t) => before.get(t.name) !== JSON.stringify(t.values)).map((t) => t.name));
  }, [set, previous, spec.path]);

  const byType = (types: TokenType[]) => set?.tokens.filter((t) => types.includes(t.type)) ?? [];
  const sections = SECTIONS.filter((s) =>
    s.id === "components"
      ? byType(["color"]).length > 0
      : s.id === "rules"
        ? !!set?.tokens.some((t) => t.description)
        : byType(s.types).length > 0,
  );

  const goTo = (id: Section) => {
    setSection(id);
    document.getElementById(`ds-${artifact.id}-${id}`)?.scrollIntoView({ block: "start", behavior: "smooth" });
  };
  const onScroll = () => {
    const el = scroller.current;
    if (!el) return;
    let cur = sections[0]?.id;
    for (const s of sections) {
      const h = document.getElementById(`ds-${artifact.id}-${s.id}`);
      if (h && h.offsetTop - el.offsetTop <= el.scrollTop + 40) cur = s.id;
    }
    if (cur) setSection(cur);
  };

  const stem = baseName(spec.path).replace(/\.(tokens\.)?(json|css)$|\.tokens$/i, "");
  const download = (name: string, body: string) =>
    void api.download(name, body).then(
      (ok) => ok && toast.show({ tone: "success", message: `Saved ${name}` }),
      (e) => toast.show({ tone: "danger", message: String(e) }),
    );
  const copy = (v: string) =>
    void navigator.clipboard.writeText(v).then(() => toast.show({ tone: "success", message: `Copied ${v}` }));

  useArtifactExport(artifact.id, { text: () => text ?? "", fileName: baseName(spec.path), openPath: spec.path });

  if (error && text === null) return <BodyState error={error} onRetry={() => refreshArtifact(artifact.id)} />;
  if (text === null || !parsed) return <BodyState loading />;
  if (!set)
    return (
      <BodyState
        error={`This token file couldn't be read: ${parsed.error}`}
        onRetry={() => openArtifact({ kind: "code", root: spec.root, path: spec.path })}
      />
    );

  const colours = byType(["color"]);
  const base = colours.filter((t) => !t.alias);
  const aliases = colours.filter((t) => t.alias);
  const v = (names: string[], type?: TokenType) => pick(set, values, names, type);
  const ui = {
    bg: v(["bg", "background", "surface", "page", "canvas", "base"], "color") ?? "white",
    card: v(["surface-card", "card", "surface", "panel", "bg-elevated"], "color"),
    text: v(["text", "fg", "foreground", "ink", "text-primary", "on-surface"], "color") ?? "black",
    muted: v(["text-muted", "muted", "fg-muted", "text-secondary", "subtle"], "color"),
    primary: v(["primary", "brand", "accent", "action"], "color"),
    onPrimary: v(["on-primary", "primary-foreground", "on-brand", "primary-text"], "color") ?? "white",
    line: v(["line", "border", "divider", "outline", "line-strong"], "color"),
    danger: v(["danger", "error", "destructive", "critical"], "color"),
    success: v(["success", "positive", "ok"], "color"),
    radius: v(["radius-md", "md", "radius", "rounded", "radius-sm"], "radius"),
    font: v(["font-sans", "sans", "font", "body", "font-body", "family-sans"], "font"),
    mono: v(["font-mono", "mono", "code"], "font"),
  };

  const checks = [
    ["text", ui.text, "bg", ui.bg],
    ["text-muted", ui.muted, "bg", ui.bg],
    ["on-primary", ui.onPrimary, "primary", ui.primary],
    ["primary", ui.primary, "bg", ui.bg],
    ["danger", ui.danger, "bg", ui.bg],
  ]
    .filter(([, f, , b]) => f && b)
    .map(([fn, f, bn, b]) => ({ label: `${fn} on ${bn}`, ratio: contrast(f!, b!) }))
    .filter((c): c is { label: string; ratio: number } => c.ratio !== null);

  const Swatch = ({ t }: { t: Token }) => {
    const value = values.get(t.name) ?? "";
    return (
      <Button
        variant="ghost"
        onClick={() => copy(value)}
        title={t.description ?? `Copy ${value}`}
        className={`h-auto! flex-col items-stretch! gap-0! overflow-hidden rounded-lg! border-line! bg-surface-card! p-0! text-left ${changed.has(t.name) ? "ring-2 ring-success" : ""}`}
      >
        <span className="block h-14 border-b border-line" style={{ background: value }} />
        <span className="flex flex-col gap-0.5 px-2.5 py-2">
          <span className="flex items-center gap-1.5 truncate text-[12px] text-text">
            <span className="truncate">{t.name}</span>
            {changed.has(t.name) && <Badge tone="success">changed</Badge>}
          </span>
          <span className="truncate font-mono text-[11px] text-text-muted">{value}</span>
        </span>
      </Button>
    );
  };

  const paper: CSSProperties = { background: ui.bg, color: ui.text, fontFamily: ui.font, borderColor: ui.line };
  const radius = ui.radius ?? "8px";
  const btn = (bg: string | undefined, fg: string, border?: string): CSSProperties => ({
    background: bg ?? "transparent",
    color: fg,
    border: `1px solid ${border ?? bg ?? "transparent"}`,
    borderRadius: radius,
    padding: "7px 14px",
    fontSize: 13,
    fontWeight: 500,
    lineHeight: 1.2,
    display: "inline-block",
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {set.modes.length > 1 && set.modes.length <= 5 && (
              <Segmented
                size="sm"
                aria-label="Mode"
                value={activeMode}
                onChange={setMode}
                options={set.modes.map((m) => ({ value: m, label: m[0].toUpperCase() + m.slice(1) }))}
              />
            )}
            {set.modes.length > 5 && (
              <Menu
                label="Mode"
                trigger={(t) => (
                  <MenuButton trigger={t} icon="moon">
                    {activeMode}
                  </MenuButton>
                )}
              >
                {set.modes.map((m) => (
                  <MenuItem key={m} onSelect={() => setMode(m)}>
                    {m}
                  </MenuItem>
                ))}
              </Menu>
            )}
            <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />
            <Menu
              label="Export"
              width={220}
              trigger={(t) => (
                <MenuButton trigger={t} icon="download">
                  Export
                </MenuButton>
              )}
            >
              <MenuItem onSelect={() => download(`${stem}.css`, toCss(set))}>CSS variables (.css)</MenuItem>
              <MenuItem onSelect={() => download(`${stem}.tokens.json`, toDtcg(set))}>Design tokens (.json)</MenuItem>
              <MenuItem onSelect={() => download(`${stem}.tailwind.css`, toTailwind(set))}>
                Tailwind @theme (.css)
              </MenuItem>
            </Menu>
          </>
        }
      >
        <span className="truncate text-text">{stem}</span>
        <span className="shrink-0 font-mono">
          {set.tokens.length} tokens · {set.modes.length} mode{set.modes.length === 1 ? "" : "s"}
          {changed.size ? ` · ${changed.size} changed` : ""}
        </span>
      </SubHeader>
      <div className="flex min-h-0 flex-1">
        <nav
          aria-label="Sections"
          className="flex w-44 shrink-0 flex-col gap-0.5 overflow-y-auto border-r border-line bg-surface-sunk p-2"
        >
          {sections.map((s) => (
            <Button
              key={s.id}
              size="sm"
              variant="ghost"
              aria-current={section === s.id ? "true" : undefined}
              className={`w-full justify-between ${section === s.id ? "bg-surface-raised text-text" : ""}`}
              onClick={() => goTo(s.id)}
            >
              <span>{s.label}</span>
              {s.types.length > 0 && (
                <span className="font-mono text-[10.5px] text-text-muted">{byType(s.types).length}</span>
              )}
            </Button>
          ))}
          <span className="flex-1" />
          <Button
            size="sm"
            variant="ghost"
            icon="code"
            onClick={() => openArtifact({ kind: "code", root: spec.root, path: spec.path })}
          >
            Edit source
          </Button>
        </nav>
        <div ref={scroller} onScroll={onScroll} className="relative min-w-0 flex-1 overflow-y-auto px-5 py-4">
          <div className="flex max-w-[1100px] flex-col gap-8 pb-16">
            {base.length > 0 && (
              <section>
                <Heading id={`ds-${artifact.id}-colours`}>Colours</Heading>
                <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-2.5">
                  {base.map((t) => (
                    <Swatch key={t.name} t={t} />
                  ))}
                </div>
                {checks.length > 0 && (
                  <ul className="mt-3 flex flex-wrap gap-x-4 gap-y-1.5 rounded-lg border border-line bg-surface-card px-3 py-2 text-[12px] text-text-secondary">
                    {checks.map((c) => {
                      const tone = c.ratio >= 4.5 ? "success" : c.ratio >= 3 ? "warning" : "danger";
                      return (
                        <li key={c.label} className="flex items-center gap-1.5">
                          <Icon name={tone === "success" ? "check" : "alert"} size={12} className={CHECK_TEXT[tone]} />
                          {c.label} <span className="font-mono">{c.ratio.toFixed(1)}:1</span>
                          <span className="text-text-muted">
                            {tone === "success" ? "AA" : tone === "warning" ? "AA large only" : "fails AA"}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                )}
                {aliases.length > 0 && (
                  <details className="mt-3 text-[12px] text-text-secondary">
                    <summary className="cursor-pointer text-text-muted">{aliases.length} aliases</summary>
                    <div className="mt-2 grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-x-4 gap-y-1">
                      {aliases.map((t) => (
                        <span key={t.name} className="flex items-center gap-2 truncate">
                          <span
                            className="size-3 shrink-0 rounded-sm border border-line"
                            style={{ background: values.get(t.name) }}
                          />
                          <span className="truncate">{t.name}</span>
                          <span className="truncate font-mono text-text-muted">
                            → {(t.values[activeMode] ?? t.values.default ?? "").replace(/^var\(--|\)$|[{}]/g, "")}
                          </span>
                        </span>
                      ))}
                    </div>
                  </details>
                )}
              </section>
            )}
            {byType(["font", "size", "weight"]).length > 0 && (
              <section>
                <Heading id={`ds-${artifact.id}-type`}>Typography</Heading>
                <div className="flex flex-col gap-3 rounded-lg border p-5" style={paper}>
                  {byType(["font"]).map((t) => (
                    <div key={t.name} className="grid grid-cols-[140px_1fr] items-baseline gap-4">
                      <span className="font-mono text-[11px] opacity-60">{t.name}</span>
                      <span style={{ fontFamily: values.get(t.name), fontSize: 22 }}>
                        Invoices are due in thirty days <span className="opacity-60">Aa 0123</span>
                      </span>
                    </div>
                  ))}
                  {byType(["size"]).map((t) => {
                    const size = px(values.get(t.name));
                    return (
                      <div key={t.name} className="grid grid-cols-[140px_1fr] items-baseline gap-4">
                        <span className="font-mono text-[11px] opacity-60">
                          {t.name} · {values.get(t.name)}
                        </span>
                        <span className="truncate" style={{ fontSize: size ? Math.min(size, 64) : undefined }}>
                          {size && size >= 24 ? "Payment terms" : "Invoices are due thirty days after the issue date."}
                        </span>
                      </div>
                    );
                  })}
                  {byType(["weight"]).map((t) => (
                    <div key={t.name} className="grid grid-cols-[140px_1fr] items-baseline gap-4">
                      <span className="font-mono text-[11px] opacity-60">{t.name}</span>
                      <span style={{ fontWeight: Number(values.get(t.name)) || undefined, fontSize: 18 }}>
                        Payment terms
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            )}
            {byType(["space", "radius"]).length > 0 && (
              <section>
                <Heading id={`ds-${artifact.id}-scale`}>Spacing &amp; radius</Heading>
                <div className="grid gap-x-8 gap-y-2 rounded-lg border border-line bg-surface-card p-4 text-[12px] min-[900px]:grid-cols-2">
                  <div className="flex flex-col gap-2">
                    {byType(["space"]).map((t) => (
                      <div key={t.name} className="grid grid-cols-[120px_60px_1fr] items-center gap-3">
                        <span className="truncate text-text-secondary">{t.name}</span>
                        <span className="font-mono text-text-muted">{values.get(t.name)}</span>
                        <span
                          className="h-2.5 rounded-sm bg-text-muted"
                          style={{ width: Math.min(px(values.get(t.name)) ?? 0, 240) }}
                        />
                      </div>
                    ))}
                  </div>
                  <div className="flex flex-wrap content-start gap-4">
                    {byType(["radius"]).map((t) => (
                      <figure key={t.name} className="flex flex-col items-center gap-1.5">
                        <span
                          className="size-12 border-2 border-text-muted bg-surface-raised"
                          style={{ borderRadius: values.get(t.name) }}
                        />
                        <figcaption className="text-center text-[11px] text-text-muted">
                          {t.name}
                          <br />
                          <span className="font-mono">{values.get(t.name)}</span>
                        </figcaption>
                      </figure>
                    ))}
                  </div>
                </div>
              </section>
            )}
            {byType(["shadow"]).length > 0 && (
              <section>
                <Heading id={`ds-${artifact.id}-shadows`}>Shadows</Heading>
                <div className="flex flex-wrap gap-6 rounded-lg border p-6" style={paper}>
                  {byType(["shadow"]).map((t) => (
                    <figure key={t.name} className="flex flex-col items-center gap-3">
                      <span
                        className="block h-16 w-28"
                        style={{ background: ui.card ?? ui.bg, boxShadow: values.get(t.name), borderRadius: radius }}
                      />
                      <figcaption className="font-mono text-[11px] opacity-70">{t.name}</figcaption>
                    </figure>
                  ))}
                </div>
              </section>
            )}
            {colours.length > 0 && (
              <section>
                <Heading
                  id={`ds-${artifact.id}-components`}
                  right={<span className="text-[11px] text-text-muted">Drawn from the tokens</span>}
                >
                  Components
                </Heading>
                <div
                  className="flex flex-col gap-5 rounded-lg border p-5"
                  style={paper}
                  aria-label="Sample components"
                  role="img"
                >
                  <div className="flex flex-wrap items-center gap-3">
                    <span style={btn(ui.primary, ui.onPrimary)}>Primary</span>
                    <span style={btn(ui.card ?? ui.bg, ui.text, ui.line)}>Secondary</span>
                    <span style={btn(undefined, ui.text)}>Ghost</span>
                    {ui.danger && <span style={btn(ui.danger, ui.onPrimary)}>Danger</span>}
                    <span style={{ ...btn(ui.primary, ui.onPrimary), opacity: 0.45 }}>Disabled</span>
                  </div>
                  <div className="grid gap-4 min-[900px]:grid-cols-2">
                    <div className="flex flex-col gap-1.5">
                      <span style={{ fontSize: 12, color: ui.muted ?? ui.text }}>Business name</span>
                      <span
                        style={{
                          border: `1px solid ${ui.line ?? ui.text}`,
                          borderRadius: radius,
                          padding: "8px 10px",
                          fontSize: 13,
                          background: ui.card ?? ui.bg,
                        }}
                      >
                        Northwind Studio
                      </span>
                      {ui.danger && <span style={{ fontSize: 12, color: ui.danger }}>Enter a VAT number.</span>}
                    </div>
                    <div
                      style={{
                        border: `1px solid ${ui.line ?? "transparent"}`,
                        borderRadius: radius,
                        padding: 14,
                        background: ui.card ?? ui.bg,
                      }}
                    >
                      <div style={{ fontSize: 12, color: ui.muted ?? ui.text }}>Outstanding</div>
                      <div style={{ fontSize: 24, fontWeight: 600, margin: "2px 0 8px" }}>$4,200</div>
                      <div className="flex gap-2" style={{ fontSize: 11 }}>
                        {ui.success && (
                          <span
                            style={{
                              color: ui.success,
                              border: `1px solid ${ui.success}`,
                              borderRadius: 999,
                              padding: "1px 8px",
                            }}
                          >
                            Paid 12
                          </span>
                        )}
                        {ui.danger && (
                          <span
                            style={{
                              color: ui.danger,
                              border: `1px solid ${ui.danger}`,
                              borderRadius: 999,
                              padding: "1px 8px",
                            }}
                          >
                            Late 2
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                  {ui.mono && (
                    <code style={{ fontFamily: ui.mono, fontSize: 12, color: ui.muted ?? ui.text }}>
                      POST /invoices · 201 Created
                    </code>
                  )}
                </div>
              </section>
            )}
            {byType(["other"]).length > 0 && (
              <section>
                <Heading id={`ds-${artifact.id}-other`}>Other</Heading>
                <dl className="grid grid-cols-[minmax(140px,auto)_1fr] gap-x-6 gap-y-1.5 rounded-lg border border-line bg-surface-card p-4 text-[12px]">
                  {byType(["other"]).map((t) => (
                    <div key={t.name} className="contents">
                      <dt className="text-text-secondary">{t.name}</dt>
                      <dd className="truncate font-mono text-text-muted">{values.get(t.name)}</dd>
                    </div>
                  ))}
                </dl>
              </section>
            )}
            {set.tokens.some((t) => t.description) && (
              <section>
                <Heading id={`ds-${artifact.id}-rules`}>Usage rules</Heading>
                <dl className="flex flex-col gap-2.5 text-[12.5px]">
                  {set.tokens
                    .filter((t) => t.description)
                    .map((t) => (
                      <div key={t.name} className="grid grid-cols-[160px_1fr] gap-4">
                        <dt className="truncate font-mono text-[11.5px] text-text">{t.name}</dt>
                        <dd className="text-text-secondary">{t.description}</dd>
                      </div>
                    ))}
                </dl>
              </section>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
