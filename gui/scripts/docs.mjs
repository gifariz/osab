// The help documents bundled with the app (Help > User Guide, Technical Reference, Design Code Reference,
// Verification): the HTML folders of ../docs, with their shared style and script, copied into public/docs at every
// build and dev start, the web resources they load (MathJax for the equations, the IBM Plex fonts) pointed at copies
// bundled with them, so the pages work with no internet. The sources are never edited. A source tree without the
// folders (the public copy leaves them out) gives no documents: their Help commands are then absent.

import fs from "node:fs";
import path from "node:path";

/** The documents: their folder under docs/ and the Help command that opens each. */
export const DOCUMENTS = [
  { folder: "user-guide", command: "userGuide" },
  { folder: "reference", command: "technicalReference" },
  { folder: "design-codes", command: "designCodeReference" },
  { folder: "verification", command: "verification" },
];

/** The font families' weights the pages ask for (their Google Fonts link): bundled from @fontsource, latin subsets. */
const FONTS = [
  { pkg: "ibm-plex-sans", weights: [400, 500, 600] },
  { pkg: "ibm-plex-sans-condensed", weights: [500, 600] },
  { pkg: "ibm-plex-mono", weights: [400, 500] },
];

const MATHJAX_CDN = /https:\/\/cdnjs\.cloudflare\.com\/ajax\/libs\/mathjax\/3\.2\.2\/es5\/tex-svg(?:\.min)?\.js/g;
const GOOGLE_FONTS = /<link rel="stylesheet" href="https:\/\/fonts\.googleapis\.com\/css2\?[^"]*">/g;
const PRECONNECT = /<link rel="preconnect" href="https:\/\/fonts\.(?:googleapis|gstatic)\.com"[^>]*>\s*\n?/g;

/** The shared files at the top of docs/ the pages may load (style sheets, scripts, pictures, fonts): every one is copied, by kind, not by name. */
const SHARED = /\.(css|js|mjs|svg|png|jpe?g|gif|webp|ico|woff2?)$/i;

/** Every HTML page under `dir`, with the path from its folder back to `root`. */
function pages(dir, root) {
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...pages(p, root));
    else if (e.name.endsWith(".html")) out.push({ file: p, up: "../".repeat(path.relative(root, dir).split(path.sep).length) });
  }
  return out;
}

function copyDir(from, to) {
  fs.mkdirSync(to, { recursive: true });
  for (const e of fs.readdirSync(from, { withFileTypes: true })) {
    const a = path.join(from, e.name);
    const b = path.join(to, e.name);
    if (e.isDirectory()) copyDir(a, b);
    else fs.copyFileSync(a, b);
  }
}

/**
 * A page with its web resources pointed at the bundled copies (`up`: the path from the page's folder to the
 * docs root). Throws when a script or stylesheet still loads from the web, so a new one is never missed.
 */
export function offlinePage(html, up, name = "page") {
  const out = html
    .replace(PRECONNECT, "")
    .replace(GOOGLE_FONTS, `<link rel="stylesheet" href="${up}vendor/fonts/fonts.css">`)
    .replace(MATHJAX_CDN, `${up}vendor/mathjax/es5/tex-svg.js`);
  const web = out.match(/<(?:script[^>]*\ssrc|link[^>]*\shref)="https?:\/\/[^"]*"/g);
  if (web) throw new Error(`${name}: loads from the web after bundling: ${web.join(", ")}`);
  return out;
}


/** The fonts' style sheet (latin subsets of the weights used) and the files it names, into `to`. */
export function bundleFonts(modules, to) {
  const parts = [];
  for (const f of FONTS) {
    const dir = path.join(modules, "@fontsource", f.pkg);
    fs.mkdirSync(path.join(to, f.pkg), { recursive: true });
    for (const w of f.weights) {
      const css = fs.readFileSync(path.join(dir, `latin-${w}.css`), "utf8");
      for (const m of css.matchAll(/url\(\.\/files\/([^)]+)\)/g)) fs.copyFileSync(path.join(dir, "files", m[1]), path.join(to, f.pkg, m[1]));
      parts.push(css.replace(/url\(\.\/files\//g, `url(./${f.pkg}/`));
    }
    fs.copyFileSync(path.join(dir, "LICENSE"), path.join(to, f.pkg, "LICENSE"));
  }
  fs.writeFileSync(path.join(to, "fonts.css"), parts.join("\n"));
}

/**
 * Copies the documents of `src` (the repository's docs folder) into `out` for the app, offline: each document's
 * folder whole (whatever it holds at build time; its pages at any depth made offline), the shared style sheets,
 * scripts and pictures at the top of `src`, MathJax's TeX-to-SVG component with the TeX extensions it loads on first
 * use (`\cancel`, `\require`), and the fonts' weights the pages ask for, from `modules` (node_modules).
 * `out` is emptied first. Returns the documents copied (none: `out` is left out).
 */
export function prepareDocs({
  src,
  out,
  modules,
}) {
  fs.rmSync(out, { recursive: true, force: true });
  const present = DOCUMENTS.filter((d) => fs.existsSync(path.join(src, d.folder, "index.html")));
  if (!present.length) return [];
  fs.mkdirSync(out, { recursive: true });
  for (const e of fs.readdirSync(src, { withFileTypes: true })) if (e.isFile() && SHARED.test(e.name)) fs.copyFileSync(path.join(src, e.name), path.join(out, e.name));
  for (const d of present) {
    copyDir(path.join(src, d.folder), path.join(out, d.folder));
    for (const p of pages(path.join(out, d.folder), out)) {
      const name = path.relative(out, p.file);
      const page = offlinePage(fs.readFileSync(p.file, "utf8"), p.up, name);
      fs.writeFileSync(p.file, page);
    }
  }
  const mj = path.join(modules, "mathjax");
  fs.mkdirSync(path.join(out, "vendor", "mathjax", "es5"), { recursive: true });
  fs.copyFileSync(path.join(mj, "es5", "tex-svg.js"), path.join(out, "vendor", "mathjax", "es5", "tex-svg.js"));
  // TeX macros outside the base set are loaded on first use from input/tex/extensions (MathJax's autoload).
  copyDir(path.join(mj, "es5", "input", "tex", "extensions"), path.join(out, "vendor", "mathjax", "es5", "input", "tex", "extensions"));
  fs.copyFileSync(path.join(mj, "LICENSE"), path.join(out, "vendor", "mathjax", "LICENSE"));
  bundleFonts(modules, path.join(out, "vendor", "fonts"));
  return present.map((d) => d.command);
}
