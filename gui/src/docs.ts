// The help documents bundled with the app (gui/scripts/docs.mjs): the Help command of each document the build copied.
// A build from a source tree without the documents (the public copy) has none, and the commands are absent.

declare const __OSAB_DOCS__: string[] | undefined;

/** The Help commands of the documents in this build. */
export const HELP_DOCUMENTS: readonly string[] = typeof __OSAB_DOCS__ === "undefined" ? [] : __OSAB_DOCS__;

/** Each document's start page, from the app's root. */
export const DOC_PAGES: Record<string, string> = {
  userGuide: "docs/user-guide/index.html",
  technicalReference: "docs/reference/index.html",
  designCodeReference: "docs/design-codes/index.html",
  verification: "docs/verification/index.html",
};

/** The Help menu's items: the documents the build has, then About (and the web demo's welcome first). */
export function helpItems(documents: readonly string[], demo: boolean): string[] {
  return [...(demo ? ["welcome"] : []), ...documents, ...(documents.length ? ["-"] : []), "about"];
}
