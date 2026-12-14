import { useState } from "react";
import type { ChatRef, McpServerStatus } from "../chats/api";
import { api as chatApi } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { api } from "../extensions/client";
import { useLoaded } from "../lib/useLoaded";
import { Button, LedgerRow, StatusDot, type Status } from "../ui";

/** How a Claude Code connector state reads in the panel: a dot and a word. */
function describe(status: string): { dot: Status; word: string; broken: boolean } {
  switch (status) {
    case "connected":
      return { dot: "done", word: "connected", broken: false };
    case "failed":
      return { dot: "failed", word: "failed", broken: true };
    case "needs-auth":
      return { dot: "review", word: "needs sign-in", broken: true };
    case "pending":
      return { dot: "running", word: "connecting", broken: false };
    case "disabled":
      return { dot: "idle", word: "off", broken: false };
    default:
      return { dot: "queued", word: status, broken: false };
  }
}

/** "3 connected", or "1 to reconnect" when something needs attention. */
function summarize(servers: McpServerStatus[]): string {
  const broken = servers.filter((s) => describe(s.status).broken).length;
  if (broken > 0) return `${broken} to reconnect`;
  const connected = servers.filter((s) => s.status === "connected").length;
  if (connected === 0 && servers.some((s) => s.status === "pending")) return "connecting";
  return `${connected} connected`;
}

/**
 * Connectors of the open chat (T-074): the MCP servers and connectors Claude Code runs it with.
 * A Claude Code run reports each server's live state (connected, failed, needs sign-in,
 * connecting) when it starts, and a failed or signed-out one can be reconnected while that run's
 * process is alive. Without live data (history opened before any run, other providers) the row
 * falls back to the machine's list from the Extensions inventory, which says on or off only.
 * Hidden when there are none.
 */
export function ChatConnectorsSection({ chat }: { chat: ChatRef }) {
  const [inventory] = useLoaded(() => api.listExtensions());
  const live = useLiveChat(chat);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const servers = live.mcpServers ?? [];
  const isLive = servers.length > 0;
  const runId = live.mcpRunId;

  const inventoryRows =
    inventory.status === "ready"
      ? inventory.value.extensions.filter(
          (e) => (e.kind === "mcp" || e.kind === "connector") && (e.tool === "claudeCode" || e.tool === "claudeAi"),
        )
      : [];
  if (!isLive && inventoryRows.length === 0) return null;

  const reconnect = async (name: string) => {
    if (!runId) return;
    setBusy(name);
    setError(null);
    try {
      await chatApi.reconnectMcpServer(runId, name);
    } catch (e) {
      setError(typeof e === "string" ? e : `Couldn't reconnect ${name}.`);
    } finally {
      setBusy(null);
    }
  };

  const summary = isLive ? summarize(servers) : `${inventoryRows.filter((e) => e.enabled).length} on`;
  const attention = isLive && servers.some((s) => describe(s.status).broken);
  return (
    <LedgerRow
      icon="plug"
      label="Connectors"
      value={summary}
      autoOpen={attention}
      storageKey="hub.ledger.panel.connectors"
    >
      {isLive &&
        servers.map((s) => {
          const d = describe(s.status);
          return (
            <div key={s.name} className="flex min-h-6 items-center gap-2 text-[12px]" title={s.name}>
              <span className="min-w-0 flex-1 truncate text-text-secondary">{s.name}</span>
              <StatusDot status={d.dot} label={d.word} />
              {d.broken && runId && (
                <Button
                  variant="secondary"
                  size="sm"
                  busy={busy === s.name}
                  disabled={busy !== null}
                  aria-label={`Reconnect ${s.name}`}
                  onClick={() => void reconnect(s.name)}
                >
                  Reconnect
                </Button>
              )}
            </div>
          );
        })}
      {!isLive &&
        inventoryRows.map((e) => (
          <div key={e.id} className="flex min-h-6 items-center gap-2 text-[12px]" title={e.description ?? e.name}>
            <span className="min-w-0 flex-1 truncate text-text-secondary">{e.name}</span>
            <StatusDot status={e.enabled ? "done" : "idle"} label={e.enabled ? "on" : "off"} />
          </div>
        ))}
      {!isLive && (
        <p className="text-[11px] text-text-muted">
          The machine&apos;s list. This chat shows live connection states once it runs.
        </p>
      )}
      {isLive && !runId && <p className="text-[11px] text-text-muted">Send a message to reconnect a connector.</p>}
      {isLive && error && (
        <p role="alert" className="text-[11px] text-danger">
          {error}
        </p>
      )}
    </LedgerRow>
  );
}
