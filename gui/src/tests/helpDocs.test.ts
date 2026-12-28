// The help documents bundled with the app (gui/scripts/docs.mjs, docs.ts): the HTML documents copied
// offline (no script, style sheet or font from the web; MathJax and the fonts bundled; every link between pages
// leads to a page that is there), a source tree without them (the public copy) giving no documents and no Help
// commands, and the Help menu's items.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { afterAll, describe, expect, it } from "vitest";

import { DOCUMENTS, offlinePage, prepareDocs } from "../../scripts/docs.mjs";
import { DOC_PAGES, HELP_DOCUMENTS, helpItems } from "../docs";

const gui = fileURLToPath(new URL("../../", import.meta.url));
const src = path.join(gui, "..", "docs");
const modules = path.join(gui, "node_modules");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "osab-docs-"));
afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));

const hasDocs = fs.existsSync(path.join(src, "user-guide", "index.html"));

describe("the documents copied for the app", () => {
  it.runIf(hasDocs)("are the four documents, offline, every page's links leading to pages that are there", () => {
    const out = path.join(tmp, "full");
    expect(prepareDocs({ src, out, modules })).toEqual(["userGuide", "technicalReference", "designCodeReference", "verification"]);
    for (const page of Object.values(DOC_PAGES)) expect(fs.existsSync(path.join(out, page.replace(/^docs\//, ""))), page).toBe(true);
    for (const f of ["style.css", "nav.js", "vendor/mathjax/es5/tex-svg.js", "vendor/mathjax/LICENSE", "vendor/fonts/fonts.css", "vendor/fonts/ibm-plex-sans/LICENSE"]) expect(fs.existsSync(path.join(out, f)), f).toBe(true);
    // Every font file the style sheet names is there.
    const fonts = fs.readFileSync(path.join(out, "vendor/fonts/fonts.css"), "utf8");
    const files = [...fonts.matchAll(/url\(\.\/([^)]+)\)/g)].map((m) => m[1]);
    expect(files.length).toBeGreaterThan(6);
    for (const f of files) expect(fs.existsSync(path.join(out, "vendor/fonts", f)), f).toBe(true);
    let pages = 0;
    for (const d of DOCUMENTS) {
      for (const name of fs.readdirSync(path.join(out, d.folder)).filter((n) => n.endsWith(".html"))) {
        pages++;
        const html = fs.readFileSync(path.join(out, d.folder, name), "utf8");
        expect(html, `${d.folder}/${name}`).not.toMatch(/<(script[^>]*\ssrc|link[^>]*\shref)="https?:/);
        expect(html).not.toContain("fonts.googleapis");
        // Each page carries the documents' licence notice.
        expect(html, `${d.folder}/${name}`).toContain('class="doc-licence"');
        // Each local script, style sheet and page link resolves inside the copy.
        for (const m of html.matchAll(/(?:src|href)="([^"#:?]+)(?:#[^"]*)?"/g)) {
          const target = path.normalize(path.join(out, d.folder, m[1]));
          expect(fs.existsSync(target), `${d.folder}/${name} -> ${m[1]}`).toBe(true);
        }
      }
    }
    expect(pages).toBeGreaterThan(30);
  });


  it("a source tree without the documents gives none, and leaves no folder", () => {
    const empty = path.join(tmp, "no-docs-src");
    fs.mkdirSync(empty, { recursive: true });
    fs.writeFileSync(path.join(empty, "README.md"), "docs without the HTML documents");
    const out = path.join(tmp, "none");
    fs.mkdirSync(out, { recursive: true });
    fs.writeFileSync(path.join(out, "stale.html"), "a copy from an earlier build");
    expect(prepareDocs({ src: empty, out, modules })).toEqual([]);
    expect(fs.existsSync(out)).toBe(false);
  });

  it("refuses a page that still loads a script or style sheet from the web", () => {
    const page = '<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Sans&display=swap"><script src="https://cdnjs.cloudflare.com/ajax/libs/mathjax/3.2.2/es5/tex-svg.min.js" async></script>';
    expect(offlinePage(page, "../")).toBe('<link rel="stylesheet" href="../vendor/fonts/fonts.css"><script src="../vendor/mathjax/es5/tex-svg.js" async></script>');
    expect(() => offlinePage('<script src="https://example.org/x.js"></script>', "../", "x.html")).toThrow(/x\.html: loads from the web/);
  });
});

describe("the Help menu", () => {
  it("lists the documents the build has, then About; none in a build without them", () => {
    expect(helpItems(["userGuide", "technicalReference", "designCodeReference", "verification"], false)).toEqual(["userGuide", "technicalReference", "designCodeReference", "verification", "-", "about"]);
    expect(helpItems([], false)).toEqual(["about"]);
    expect(helpItems([], true)).toEqual(["welcome", "about"]);
    // The unit tests' build has none (the copy is made for dev and builds only).
    expect(HELP_DOCUMENTS).toEqual([]);
  });
});
