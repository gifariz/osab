// Types of docs.mjs (the help documents' build step), for vite.config.ts and the unit tests.
export const DOCUMENTS: { folder: string; command: string }[];
export function bundleFonts(modules: string, to: string): void;
export function offlinePage(html: string, up: string, name?: string): string;
export function prepareDocs(paths: {
  src: string;
  out: string;
  modules: string;
}): string[];
