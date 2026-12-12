// Git artifact (T-064): the repository's history as a lane graph, with branch and tag chips
// (job branches hub/job-N and task branches included). Selecting a commit shows its message
// and files; a file opens that commit's patch in a diff tab. Uncommitted work opens the
// working-tree diff.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Badge, Button, EmptyState, Icon, ListRow, inputClass } from "../ui";
import { formatAge } from "../lib/time";
import { api } from "./client";
import { layoutGraph, refChips, type GraphRow } from "./gitGraph";
import { BodyState, SubHeader, useArtifactExport } from "./parts";
import { openArtifact, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { CommitDetail, GitLog } from "./api";

type GitSpec = Extract<ArtifactSpec, { kind: "git" }>;

const ROW = 30;
const LANE = 14;
const PAD = 10;
const LANE_COLORS = ["var(--text-secondary)", "var(--heat-3)", "var(--text-muted)", "var(--heat-2)"];
const laneX = (l: number) => PAD + l * LANE;
const laneColor = (l: number) => LANE_COLORS[l % LANE_COLORS.length];

function GraphCell({ row, lanes, head }: { row: GraphRow; lanes: number; head: boolean }) {
  const mid = ROW / 2;
  const w = PAD * 2 + Math.max(0, lanes - 1) * LANE;
  return (
    <svg width={w} height={ROW} className="block shrink-0" aria-hidden="true">
      {row.through.map((l) => (
        <line key={`t${l}`} x1={laneX(l)} y1={0} x2={laneX(l)} y2={ROW} stroke={laneColor(l)} strokeWidth={1.5} />
      ))}
      {row.up.map((l) => (
        <path
          key={`u${l}`}
          d={
            l === row.lane
              ? `M${laneX(l)} 0 V${mid}`
              : `M${laneX(l)} 0 C${laneX(l)} ${mid} ${laneX(row.lane)} ${mid * 0.4} ${laneX(row.lane)} ${mid}`
          }
          stroke={laneColor(l)}
          strokeWidth={1.5}
          fill="none"
        />
      ))}
      {row.down.map(([from, to], i) => (
        <path
          key={`d${i}`}
          d={
            from === to
              ? `M${laneX(from)} ${mid} V${ROW}`
              : `M${laneX(from)} ${mid} C${laneX(from)} ${ROW} ${laneX(to)} ${mid} ${laneX(to)} ${ROW}`
          }
          stroke={laneColor(to)}
          strokeWidth={1.5}
          fill="none"
        />
      ))}
      <circle
        cx={laneX(row.lane)}
        cy={mid}
        r={head ? 5 : 4}
        fill={head ? "var(--accent)" : "var(--bg)"}
        stroke={head ? "var(--accent)" : laneColor(row.lane)}
        strokeWidth={1.75}
      />
    </svg>
  );
}

export default function GitArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as GitSpec;
  const [log, setLog] = useState<GitLog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<CommitDetail | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [query, setQuery] = useState("");

  const load = useCallback(async () => {
    try {
      const l = await api.gitLog(spec.root, 300);
      setLog(l);
      setError(null);
      setSelected((s) => s ?? l.head);
    } catch (e) {
      setError(String(e));
    }
  }, [spec.root]);

  useEffect(() => {
    void load();
  }, [load, artifact.rev]);

  useEffect(() => {
    setDetail(null);
    setDetailError(null);
    if (!selected) return;
    let alive = true;
    api
      .commit(spec.root, selected)
      .then((d) => alive && setDetail(d))
      .catch((e) => alive && setDetailError(String(e)));
    return () => {
      alive = false;
    };
  }, [selected, spec.root]);

  const graph = useMemo(() => layoutGraph(log?.commits ?? []), [log]);
  const q = query.trim().toLowerCase();
  const rows = q
    ? graph.rows.filter(
        (r) =>
          r.commit.subject.toLowerCase().includes(q) ||
          r.commit.author.toLowerCase().includes(q) ||
          r.commit.sha.startsWith(q),
      )
    : graph.rows;

  useArtifactExport(artifact.id, {
    text: () => (log?.commits ?? []).map((c) => `${c.sha.slice(0, 7)} ${c.subject} (${c.author})`).join("\n"),
    fileName: "history.txt",
    openFolder: true,
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {log && log.dirty > 0 && (
              <Button size="sm" icon="diff" onClick={() => openArtifact({ kind: "diff", root: spec.root })}>
                {log.dirty} uncommitted
              </Button>
            )}
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              iconOnly
              aria-label="Refresh"
              title="Refresh"
              onClick={() => void load()}
            />
          </>
        }
      >
        {log?.branch && (
          <Badge icon="branch" mono>
            {log.branch}
          </Badge>
        )}
        {log && <span className="shrink-0 font-mono text-[11px]">{log.commits.length} commits</span>}
        <input
          className={`${inputClass({ size: "sm" })} ml-2 max-w-56`}
          placeholder="Search commits"
          aria-label="Search commits"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </SubHeader>
      {error && <BodyState error={error} onRetry={() => void load()} />}
      {!error && !log && <BodyState loading />}
      {log && !log.isRepo && (
        <EmptyState icon="branch" title="This folder isn't a git repository">
          Run git init in the terminal to start tracking it.
        </EmptyState>
      )}
      {log?.isRepo && log.commits.length === 0 && <EmptyState icon="commit" title="No commits yet" />}
      {log?.isRepo && log.commits.length > 0 && (
        <div className="flex min-h-0 flex-1 flex-col">
          <div role="list" aria-label="Commits" className="min-h-0 flex-1 overflow-auto bg-surface-sunk">
            {rows.map((r) => {
              const head = r.commit.sha === log.head;
              const on = selected === r.commit.sha;
              return (
                <div key={r.commit.sha} role="listitem" className="flex items-center pr-3" style={{ height: ROW }}>
                  {!q && <GraphCell row={r} lanes={graph.lanes} head={head} />}
                  <div className="min-w-0 flex-1">
                    <ListRow
                      selected={on}
                      onClick={() => setSelected(r.commit.sha)}
                      trail={
                        <>
                          <span className="max-w-36 truncate text-[11px] text-text-muted">{r.commit.author}</span>
                          <span className="w-8 text-right font-mono text-[11px] text-text-muted">
                            {formatAge(r.commit.timeMs)}
                          </span>
                          <span className="font-mono text-[11px] text-text-tertiary">{r.commit.sha.slice(0, 7)}</span>
                        </>
                      }
                    >
                      <span className="flex min-w-0 items-center gap-1.5">
                        {refChips(r.commit.refs).map((c) => (
                          <Badge
                            key={c.name}
                            mono
                            tone={c.kind === "head" ? "accent" : "neutral"}
                            icon={c.kind === "tag" ? "bolt" : c.kind === "remote" ? "cloud" : "branch"}
                          >
                            {c.name}
                          </Badge>
                        ))}
                        <span className={`truncate ${head ? "text-text" : ""}`}>{r.commit.subject}</span>
                      </span>
                    </ListRow>
                  </div>
                </div>
              );
            })}
          </div>
          <div className="flex h-[38%] min-h-44 shrink-0 flex-col border-t border-line">
            {detailError && <p className="p-4 text-[12px] text-danger">{detailError}</p>}
            {!detail && !detailError && <BodyState loading />}
            {detail && (
              <div className="flex min-h-0 flex-1">
                <div className="flex min-w-0 flex-1 flex-col gap-2 overflow-auto px-4 py-3">
                  <div className="flex items-center gap-2">
                    <Icon name="commit" size={14} className="text-text-tertiary" />
                    <span className="font-mono text-[12px] text-text-secondary">{detail.sha.slice(0, 12)}</span>
                    <span className="text-[12px] text-text-muted">
                      {detail.author} · {new Date(detail.timeMs).toLocaleString()}
                    </span>
                  </div>
                  <p className="text-[13px] font-medium text-text">{detail.message.split("\n")[0]}</p>
                  {detail.message.includes("\n") && (
                    <p className="text-[12px] whitespace-pre-wrap text-text-tertiary">
                      {detail.message.split("\n").slice(1).join("\n").trim()}
                    </p>
                  )}
                  <div>
                    <Button
                      size="sm"
                      icon="diff"
                      onClick={() => openArtifact({ kind: "diff", root: spec.root, commit: detail.sha })}
                    >
                      Open commit diff
                    </Button>
                  </div>
                </div>
                <div className="flex w-[45%] max-w-sm shrink-0 flex-col border-l border-line">
                  <span className="px-3 pt-3 pb-1 text-label text-text-muted">
                    {detail.files.length} file{detail.files.length === 1 ? "" : "s"} changed
                  </span>
                  <div className="min-h-0 flex-1 overflow-auto px-1.5 pb-2">
                    {detail.files.map((f) => (
                      <ListRow
                        key={f.path}
                        title={f.path}
                        onClick={() => openArtifact({ kind: "diff", root: spec.root, commit: detail.sha })}
                        lead={
                          <span
                            className={`w-3 text-center font-mono text-[11px] font-semibold ${
                              f.status === "A" ? "text-success" : f.status === "D" ? "text-danger" : "text-warning"
                            }`}
                          >
                            {f.status}
                          </span>
                        }
                        trail={
                          f.added !== null ? (
                            <span className="font-mono text-[11px]">
                              <span className="text-success">+{f.added}</span>{" "}
                              <span className="text-danger">−{f.removed}</span>
                            </span>
                          ) : (
                            <span className="text-[11px] text-text-muted">binary</span>
                          )
                        }
                      >
                        <span className="font-mono">{f.path}</span>
                      </ListRow>
                    ))}
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
