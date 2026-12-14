// File artifact (T-089): any file of the chat's folder in a read-only viewer chosen by its type
// (picture, PDF, table, JSON/YAML/TOML tree, Markdown, web page, sound, video, document), with an
// info view for everything else. It is never blank: a viewer that can't show the file hands over
// to the info view with the reason, which always offers Open, Reveal in folder and Copy path.
import { Component, useCallback, useEffect, useState, type ReactNode } from "react";
import type { FileProbe } from "../files/api";
import { files } from "../files/client";
import { fileKind } from "../files/paths";
import { InfoView, type ViewerProps } from "../files/viewers/common";
import { DataViewer, DocViewer, MarkdownViewer, TableViewer, TextViewer } from "../files/viewers/data";
import { HtmlViewer, ImageViewer, MediaViewer, PdfViewer } from "../files/viewers/media";
import type { BodyProps } from "./ArtifactPanel";
import { BodyState, useArtifactExport } from "./parts";
import type { ArtifactSpec } from "./store";

type FileSpec = Extract<ArtifactSpec, { kind: "file" }>;

/** Catches a viewer that throws while drawing, so the info view can take over. */
class Boundary extends Component<{ onError: (e: Error) => void; children: ReactNode }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch(e: Error) {
    this.props.onError(e);
  }
  render() {
    return this.state.failed ? null : this.props.children;
  }
}

function pick(rel: string, p: ViewerProps) {
  switch (fileKind(rel)) {
    case "image":
      return <ImageViewer {...p} />;
    case "pdf":
      return <PdfViewer {...p} />;
    case "audio":
      return <MediaViewer {...p} video={false} />;
    case "video":
      return <MediaViewer {...p} video />;
    case "html":
      return <HtmlViewer {...p} />;
    case "markdown":
      return <MarkdownViewer {...p} />;
    case "table":
      return <TableViewer {...p} />;
    case "data":
      return <DataViewer {...p} />;
    case "doc":
      return <DocViewer {...p} />;
    case "archive":
      return null;
    default:
      return <TextViewer {...p} />;
  }
}

export default function FileArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const [probe, setProbe] = useState<FileProbe | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [text, setText] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setFailure(null);
    files
      .probe(spec.root, [spec.path])
      .then((r) => live && (setProbe(r[0]), setError(null)))
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [spec.root, spec.path, artifact.rev]);

  const onFail = useCallback((reason: string) => setFailure(reason), []);
  const onText = useCallback((t: string | null) => setText(t), []);
  const rel = probe?.rel ?? spec.path;
  useArtifactExport(artifact.id, {
    openPath: probe?.state === "file" ? rel : undefined,
    ...(text !== null ? { text: () => text, fileName: rel.split("/").pop() } : {}),
  });

  if (error) return <BodyState error={error} />;
  if (!probe) return <BodyState loading />;
  if (probe.state !== "file") {
    return <InfoView root={spec.root} rel={rel} probe={probe} reason={probe.reason ?? "This file can't be opened."} />;
  }
  const props: ViewerProps = { root: spec.root, rel, probe, rev: artifact.rev, onFail, onText };
  const viewer = failure ? null : pick(rel, props);
  if (failure || !viewer) {
    return <InfoView root={spec.root} rel={rel} probe={probe} reason={failure ?? undefined} />;
  }
  return (
    <Boundary key={`${rel}-${artifact.rev}`} onError={(e) => setFailure(`The viewer stopped: ${e.message}`)}>
      <div className="flex min-h-0 flex-1 flex-col">{viewer}</div>
    </Boundary>
  );
}
