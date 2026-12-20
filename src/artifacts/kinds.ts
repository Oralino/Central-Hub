import type { IconName } from "../ui";
import type { ArtifactKind } from "./store";

/** The tab icon of each artifact kind. */
export const KIND_ICON: Record<ArtifactKind, IconName> = {
  code: "code",
  file: "file",
  diff: "diff",
  tree: "folder",
  terminal: "terminal",
  git: "branch",
  component: "eye",
  browser: "globe",
  task: "terminal",
  agentlog: "jobs",
  subagent: "robot",
  data: "braces",
  sqlite: "database",
  sheet: "table",
  diagram: "diagram",
  document: "document",
  pdf: "file",
  slides: "slides",
  image: "image",
  tokens: "palette",
  canvas: "canvas",
};
