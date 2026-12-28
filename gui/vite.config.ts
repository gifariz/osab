import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

import pkg from "./package.json" with { type: "json" };
import { prepareDocs } from "./scripts/docs.mjs";
import { releaseOf } from "./scripts/release.mjs";

// In the desktop app the solver runs inside the Tauri process. In a normal browser (`npm run dev:web`,
// the click tests, the web demo) it runs as WebAssembly in a worker (src/ipc/solver.worker.ts), built
// by `npm run build:wasm`. The example models come from ../tests/benchmarks.

// The help documents (scripts/docs.mjs): copied into public/docs, offline, when the source tree has them, at every
// dev start and build (not for the unit tests); the app offers a Help command for each document copied.
const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
function helpDocuments(): string[] {
  if (process.env.VITEST) return [];
  return prepareDocs({ src: here("../docs"), out: here("public/docs"), modules: here("node_modules") });
}

export default defineConfig(() => {
  const docs = helpDocuments();
  // OSAB_RELEASE_FILES: the folder of the finished Windows files, for their sizes in the download window.
  const release = releaseOf(pkg.version, process.env.OSAB_RELEASE_FILES);
  return {
    define: { __OSAB_DOCS__: JSON.stringify(docs), __OSAB_RELEASE__: JSON.stringify(release) },
    plugins: [react()],
    base: "/",
    clearScreen: false,
    server: { port: 5173, strictPort: true, fs: { allow: [".", "../tests/benchmarks"] } },
    build: { target: "es2022", chunkSizeWarningLimit: 1500, outDir: "dist" },
    worker: { format: "es" as const },
    test: { include: ["src/**/*.test.ts"] },
  };
});
