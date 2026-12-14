// Contract with the Rust `claude_web` module (T-088): Claude's own Explore and Artifacts pages in
// one native webview. Mirrors src-tauri/src/claude_web/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ClaudePage = "explore" | "artifacts";

/** Where the page's body is, in CSS pixels from the window's top left. */
export interface WebRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What the toolbar shows (`claude-web://state`). */
export interface ClaudeWebState {
  url: string;
  loading: boolean;
}

/** One Explore artifact (src-tauri/src/claude_web/data.rs `ExplorePick`). */
export interface ExplorePick {
  id: string;
  ver: string;
  /** The artifact's page on claude.ai, e.g. `/artifact/VZ6Un8f7RzJArq7wqMrE72`. */
  path: string;
  title: string;
  description: string;
  icon: string | null;
  /** Public thumbnail address, or null when the artifact has none. */
  thumb: string | null;
  listedOn: string | null;
  views: number;
  copies: number;
  creator: string | null;
}

/** Explore's own grouping of the picks (carousel, categories), as the page sends it. */
export interface ExploreModule {
  type?: string;
  title?: string;
  description?: string;
  picks?: string[];
  [key: string]: unknown;
}

export interface ExploreData {
  artifacts: ExplorePick[];
  modules: ExploreModule[];
}

/** One of the owner's artifacts (`MyArtifact`). */
export interface MyArtifact {
  title: string;
  url: string;
  kind: string | null;
  date: string | null;
  access: string | null;
  thumb: string | null;
}

export interface MyArtifacts {
  signedOut: boolean;
  items: MyArtifact[];
}

/** A public artifact's own code, cut down for a prompt (`ArtifactSource`). */
export interface ArtifactSource {
  html: string;
  totalBytes: number;
  keptBytes: number;
}

export const claudeWebApi = {
  readExplore: () => invoke<ExploreData>("claude_explore_read"),
  readMyArtifacts: () => invoke<MyArtifacts>("claude_artifacts_read"),
  artifactSource: (id: string, ver: string) => invoke<ArtifactSource>("claude_artifact_source", { id, ver }),
  open: (page: ClaudePage, r: WebRect, visible: boolean) =>
    invoke<void>("claude_web_open", { section: page, x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  bounds: (r: WebRect, visible: boolean) =>
    invoke<void>("claude_web_bounds", { x: r.x, y: r.y, w: r.w, h: r.h, visible }),
  go: (action: "back" | "forward" | "reload") => invoke<void>("claude_web_go", { action }),
  openExternal: () => invoke<void>("claude_web_open_external"),
  close: () => invoke<void>("claude_web_close"),
  onState: (cb: (s: ClaudeWebState) => void): Promise<UnlistenFn> =>
    listen<ClaudeWebState>("claude-web://state", (e) => cb(e.payload)),
};
