import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { rolldown } from "rolldown";
import type { Plugin } from "vite";
const host = process.env.TAURI_DEV_HOST;

// The live component sandbox's runtime (T-066): React, React DOM and Sucrase bundled into one
// script that the hub posts to the sandbox page as text. It is part of the lazy chunk of the
// live component artifact only, so it costs nothing until that artifact opens.
const SANDBOX_ID = "virtual:sandbox-runtime";
function sandboxRuntime(): Plugin {
  const entry = fileURLToPath(new URL("./src/artifacts/sandbox/runtime.ts", import.meta.url));
  return {
    name: "sandbox-runtime",
    resolveId: (id) => (id === SANDBOX_ID ? "\0" + SANDBOX_ID : undefined),
    async load(id) {
      if (id !== "\0" + SANDBOX_ID) return;
      this.addWatchFile(entry);
      const bundle = await rolldown({
        input: entry,
        platform: "browser",
        transform: { define: { "process.env.NODE_ENV": JSON.stringify("production") } },
      });
      const { output } = await bundle.generate({ format: "iife", minify: true });
      await bundle.close();
      return `export default ${JSON.stringify(output[0].code)};`;
    },
  };
}

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react(), tailwindcss(), sandboxRuntime()],

  build: {
    rolldownOptions: {
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        phone: fileURLToPath(new URL("./phone.html", import.meta.url)),
      },
      treeshake: {
        // The browser mocks are only used in dev builds (each `client.ts` checks `DEV`). Calling
        // them free of side effects lets a release drop their data (T-177).
        moduleSideEffects: (id) => !/[\\/](devMock\w*|mockGate|mockStates)\.tsx?$/.test(id),
      },
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
