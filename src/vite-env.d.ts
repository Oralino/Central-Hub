/// <reference types="vite/client" />

// The live component sandbox's runtime (T-066), bundled by the `sandbox-runtime` plugin in
// vite.config.ts into one script, as text.
declare module "virtual:sandbox-runtime" {
  const code: string;
  export default code;
}
