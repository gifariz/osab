// Checks every menu path in the HTML help documents and docs/USER_GUIDE.md against `menus` in ui/commands.ts
// with the English labels, plus chapter-list parity and `#id` anchor targets across docs/user-guide/ and docs/reference/, and that
// every name a page marks as the app's own (`<b class="ui">`: a field, choice or button) is a text of the app.
// The app's own texts are checked too, in both languages and with that language's menu labels: a path in a hint,
// message or read-only note is written in full, its submenu included.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import { en, type Key } from "../i18n/en";
import { id } from "../i18n/id";
import { menus, type CommandName } from "../ui/commands";
import { TABLE_TREE, type TableGroup, type TableId } from "../ui/tables/tableData";

const gui = fileURLToPath(new URL("../../", import.meta.url));
const docsRoot = path.join(gui, "..", "docs");
const hasHelpPages = fs.existsSync(path.join(docsRoot, "user-guide", "index.html"));

interface MenuSpec {
  /** Direct commands plus commands inside any submenu (since a submenu may be omitted). */
  allCommands: Set<string>;
  /** Submenu label -> set of command labels inside that submenu. */
  submenus: Map<string, Set<string>>;
}

function normLabel(s: string): string {
  return s
    .replace(/…|\.\.\./g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function buildMenuMap(): Map<string, MenuSpec> {
  const map = new Map<string, MenuSpec>();
  const helpExtra: CommandName[] = ["userGuide", "technicalReference", "designCodeReference", "verification", "welcome", "about"];

  for (const m of menus) {
    const title = normLabel(en[m.title]);
    const allCommands = new Set<string>();
    const submenus = new Map<string, Set<string>>();

    for (const entry of m.items) {
      if (entry === "-") continue;
      if (typeof entry === "string") {
        allCommands.add(normLabel(en[`cmd.${entry}` as Key]));
      } else {
        const subTitle = normLabel(en[entry.sub]);
        const subSet = new Set<string>();
        for (const item of entry.items) {
          if (item === "-") continue;
          const label = normLabel(en[`cmd.${item}` as Key]);
          subSet.add(label);
          allCommands.add(label);
        }
        submenus.set(subTitle, subSet);
      }
    }

    if (m.title === "menu.help") {
      for (const cmd of helpExtra) {
        allCommands.add(normLabel(en[`cmd.${cmd}` as Key]));
      }
    }

    map.set(title, { allCommands, submenus });
  }
  return map;
}

function decodeHtmlEntities(s: string): string {
  return s
    .replace(/&gt;/g, ">")
    .replace(/&lt;/g, "<")
    .replace(/&amp;/g, "&")
    .replace(/&hellip;/g, "…")
    .replace(/&nbsp;/g, " ")
    .replace(/&middot;/g, "·")
    .replace(/&rarr;/g, "→")
    .replace(/&ndash;/g, "–")
    .replace(/&mdash;/g, "—")
    .replace(/&ldquo;|&rdquo;/g, '"')
    .replace(/&lsquo;|&rsquo;/g, "'")
    .replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n)));
}

/** Strips <script>, <style>, <svg> blocks while preserving newline counts so line numbers stay exact. */
function stripIgnoredHtmlBlocks(html: string): string {
  return html.replace(/<(script|style|svg)\b[\s\S]*?<\/\1>/gi, (m) => m.replace(/[^\n]/g, ""));
}

/**
 * Turns one line of HTML into text segments separated by `\0` at block/cell/shortcut boundaries,
 * keeping inline tags (`<strong>`, `<b>`, `<span>`, `<code>`, `<em>`, etc.) unwrapped.
 */
function htmlLineToSegments(line: string): string[] {
  const withSeps = line
    .replace(/<kbd\b[^>]*>[\s\S]*?<\/kbd>/gi, "\0")
    .replace(/<\/?(?:td|th|tr|p|li|div|br|h[1-6]|dt|dd|figcaption|summary|option|button|a|nav|aside|header|footer|section|main|ul|ol|table|thead|tbody)\b[^>]*>/gi, "\0")
    .replace(/<[^>]+>/g, "");
  return decodeHtmlEntities(withSeps)
    .replace(/\s*·\s*/g, "\0")
    .replace(/\s{2,}/g, "\0")
    .split("\0");
}

/** Turns one Markdown line into text segments (splitting table cells and stripping inline emphasis/code). */
function mdLineToSegments(line: string): string[] {
  return line
    .split("|")
    .map((seg) =>
      seg
        .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
        .replace(/\*\*([^*]+)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
        .replace(/\*([^*]+)\*/g, "$1"),
    );
}

/** Joins wrapped `**...**` spans onto their starting line so line numbers stay accurate. */
function unwrapBoldMarkdown(lines: string[]): string[] {
  const out = [...lines];
  for (let i = 0; i < out.length - 1; i++) {
    const count = (out[i].match(/\*\*/g) ?? []).length;
    if (count % 2 === 1) {
      const nextClose = out[i + 1].indexOf("**");
      if (nextClose >= 0) {
        out[i] = `${out[i]} ${out[i + 1].slice(0, nextClose + 2)}`;
        out[i + 1] = out[i + 1].slice(nextClose + 2);
      }
    }
  }
  return out;
}

/** True when `candidate` matches a label in `allowed` (either exact, or as a prefix followed by lowercase prose/punctuation). */
function matchAllowedLabel(rawSegment: string, allowed: Set<string>): boolean {
  const seg = normLabel(rawSegment);
  if (!seg) return false;
  if (allowed.has(seg)) return true;

  // "A / B" means both A and B (when not itself a single command like "Floor / Beam Cracking").
  if (seg.includes("/")) {
    const parts = seg.split(/\s*\/\s*/).map(normLabel);
    if (parts.length >= 2 && parts.every((p) => p.length > 0 && matchAllowedLabel(p, allowed))) {
      return true;
    }
  }

  // Sort longest first so e.g. "Save As" matches before "Save".
  const sorted = [...allowed].sort((a, b) => b.length - a.length);
  for (const label of sorted) {
    if (!seg.startsWith(label)) continue;
    const rest = seg.slice(label.length);
    if (!rest) return true;
    // Must end at a word boundary, followed by closing paren or lowercase prose (e.g. "to add", "dialog") or digits/(.
    if (/^(?:\)|\s+(?:[a-z]|[0-9(]))/.test(rest)) return true;
  }
  return false;
}

/** Checks one extracted path `Menu > part1 [> part2 ...]` against `menuMap`. */
function isPathValid(menuName: string, restParts: string[], menuMap: Map<string, MenuSpec>): boolean {
  const spec = menuMap.get(menuName);
  if (!spec || restParts.length === 0) return false;
  const first = normLabel(restParts[0]);
  if (!first) return false;

  // Case 1: Menu > Submenu > Command [> tab/table...]
  const subSet = spec.submenus.get(first);
  if (subSet) {
    if (restParts.length < 2) return true;
    return matchAllowedLabel(restParts[1], subSet);
  }

  // Case 2: Menu > Command [> tab/table...] (submenu may be omitted)
  if (matchAllowedLabel(first, spec.allCommands)) return true;

  return false;
}

interface BadPath {
  file: string;
  line: number;
  pathText: string;
}

function checkFilePaths(filePath: string, relName: string, isHtml: boolean, menuMap: Map<string, MenuSpec>): BadPath[] {
  const raw = fs.readFileSync(filePath, "utf8");
  const text = isHtml ? stripIgnoredHtmlBlocks(raw) : raw;
  const rawLines = text.split(/\r?\n/);
  const lines = isHtml ? rawLines : unwrapBoldMarkdown(rawLines);
  const menuNames = [...menuMap.keys()];
  const menuAlt = menuNames.join("|");
  // Split two full menu paths joined by "/" or "and" / "or" so each path is checked independently.
  const splitPairRe = new RegExp(`\\s+(?:/|and|or)\\s+(?=(?:${menuAlt})\\s*>)`, "g");
  const menuRe = new RegExp(`(?<!(?:Display|Analysis|Other|Snap)\\s)\\b(${menuAlt})\\s*>\\s*([^.;:,[\\]{}\\n\\0—–"]+)(?=$|[.;:,[\\]{}\\n\\0—–"])`, "g");
  const bad: BadPath[] = [];
  let inFence = false;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!isHtml && /^\s*```/.test(line)) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;

    const segments = (isHtml ? htmlLineToSegments(line) : mdLineToSegments(line)).flatMap((s) => s.split(splitPairRe));
    for (const seg of segments) {
      menuRe.lastIndex = 0;
      let m: RegExpExecArray | null;
      while ((m = menuRe.exec(seg)) !== null) {
        const menuName = m[1];
        const tail = m[2].trim();
        if (!tail || /^[0-9=<-]/.test(tail)) continue;
        const parts = tail.split(/\s*>\s*/).map((p) => p.trim()).filter(Boolean);
        if (!parts.length) continue;
        if (!isPathValid(menuName, parts, menuMap)) {
          bad.push({
            file: relName,
            line: i + 1,
            pathText: `${menuName} > ${parts.slice(0, 2).join(" > ")}`,
          });
        }
      }
    }
  }
  return bad;
}

function listHtmlFiles(dir: string): string[] {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".html"))
    .sort()
    .map((f) => path.join(dir, f));
}

describe("menu paths in help pages and USER_GUIDE.md", () => {
  const menuMap = buildMenuMap();

  it("every menu path in docs/USER_GUIDE.md matches menus in ui/commands.ts", () => {
    const ugPath = path.join(docsRoot, "USER_GUIDE.md");
    const bad = checkFilePaths(ugPath, "docs/USER_GUIDE.md", false, menuMap);
    expect(
      bad.map((b) => `${b.file}:${b.line}: ${b.pathText}`),
      "Invalid menu paths in docs/USER_GUIDE.md",
    ).toEqual([]);
  });

  it.runIf(hasHelpPages)("every menu path in docs/user-guide, docs/reference, docs/design-codes and docs/verification matches menus in ui/commands.ts", () => {
    const dirs = ["user-guide", "reference", "design-codes", "verification"];
    const bad: BadPath[] = [];
    for (const d of dirs) {
      for (const f of listHtmlFiles(path.join(docsRoot, d))) {
        const rel = `docs/${d}/${path.basename(f)}`;
        bad.push(...checkFilePaths(f, rel, true, menuMap));
      }
    }
    expect(
      bad.map((b) => `${b.file}:${b.line}: ${b.pathText}`),
      "Invalid menu paths in HTML help pages",
    ).toEqual([]);
  });

  it.runIf(hasHelpPages).each(["user-guide", "reference", "verification"])("every docs/%s page has the same chapter list in the same order with its own page marked", (folder) => {
    const files = listHtmlFiles(path.join(docsRoot, folder));
    expect(files.length).toBeGreaterThan(0);

    interface ChapterList {
      file: string;
      structure: string[];
      activeHrefs: string[];
      ariaCurrentHrefs: string[];
    }

    const parsed: ChapterList[] = files.map((f) => {
      const name = path.basename(f);
      const html = fs.readFileSync(f, "utf8");
      const asideMatch = html.match(/<aside\b[^>]*class="[^"]*\bchapters\b[^"]*"[^>]*>([\s\S]*?)<\/aside>/i);
      expect(asideMatch, `${name}: missing <aside class="chapters">`).not.toBeNull();
      const aside = asideMatch![1];

      const structure: string[] = [];
      const activeHrefs: string[] = [];
      const ariaCurrentHrefs: string[] = [];

      const body = aside
        .replace(/<div\b[^>]*class="[^"]*\bchapters-head\b[^"]*"[^>]*>[\s\S]*?<\/div>/gi, "")
        .replace(/<div\b[^>]*class="[^"]*\bdoc-switch\b[^"]*"[^>]*>[\s\S]*?<\/div>/gi, "");

      const tokenRe = /<summary>([\s\S]*?)<\/summary>|<a\b([^>]*)>([\s\S]*?)<\/a>/gi;
      let tm: RegExpExecArray | null;
      while ((tm = tokenRe.exec(body)) !== null) {
        if (tm[1] !== undefined) {
          structure.push(`GROUP:${normLabel(decodeHtmlEntities(tm[1].replace(/<[^>]+>/g, "")))}`);
        } else {
          const attrs = tm[2];
          const text = normLabel(decodeHtmlEntities(tm[3].replace(/<[^>]+>/g, " ")));
          const hrefMatch = attrs.match(/\bhref="([^"]+)"/i);
          const href = hrefMatch ? hrefMatch[1] : "";
          structure.push(`LINK:${href}|${text}`);
          if (/\bclass="[^"]*\bactive\b[^"]*"/i.test(attrs)) activeHrefs.push(href);
          if (/\baria-current="page"/i.test(attrs)) ariaCurrentHrefs.push(href);
        }
      }
      return { file: name, structure, activeHrefs, ariaCurrentHrefs };
    });

    const baseline = parsed[0];
    for (const p of parsed) {
      expect(p.structure, `Chapter list mismatch in docs/${folder}/${p.file} vs ${baseline.file}`).toEqual(baseline.structure);
      expect(p.activeHrefs, `Expected only ${p.file} to have class="active"`).toEqual([p.file]);
      expect(p.ariaCurrentHrefs, `Expected only ${p.file} to have aria-current="page"`).toEqual([p.file]);
    }
  });

  it.runIf(hasHelpPages)("every name marked as the app's own is one of its English texts", () => {
    const texts = new Set(Object.values(en).map((v) => normLabel(v)));
    // "Case type: Nonlinear static" is a field and its choice; a trailing ":" is the page's.
    const known = (name: string) => texts.has(name) || name.split(": ").every((part) => texts.has(normLabel(part)));
    const wrong: string[] = [];
    let seen = 0;
    for (const f of listHtmlFiles(path.join(docsRoot, "user-guide"))) {
      const lines = fs.readFileSync(f, "utf8").split(/\r?\n/);
      lines.forEach((line, i) => {
        for (const m of line.matchAll(/<b class="ui">([\s\S]*?)<\/b>/g)) {
          seen++;
          const name = normLabel(decodeHtmlEntities(m[1].replace(/<[^>]+>/g, ""))).replace(/:$/, "");
          if (!known(name)) wrong.push(`docs/user-guide/${path.basename(f)}:${i + 1}: ${name}`);
        }
      });
    }
    expect(seen).toBeGreaterThan(50);
    expect(wrong, "Names that are no text of the app").toEqual([]);
  });

  it.runIf(hasHelpPages).each(["user-guide", "reference", "verification"])("every #anchor link in docs/%s leads to an id that exists", (folder) => {
    const files = listHtmlFiles(path.join(docsRoot, folder));
    const idsByFile = new Map<string, Set<string>>();
    const htmlByFile = new Map<string, string>();

    for (const f of files) {
      const name = path.basename(f);
      const html = fs.readFileSync(f, "utf8");
      htmlByFile.set(name, html);
      const ids = new Set<string>();
      for (const m of html.matchAll(/\bid="([^"]+)"/g)) ids.add(m[1]);
      idsByFile.set(name, ids);
    }

    const broken: string[] = [];
    for (const [name, html] of htmlByFile) {
      const lines = html.split(/\r?\n/);
      for (let i = 0; i < lines.length; i++) {
        for (const m of lines[i].matchAll(/\bhref="([^"]*#[^"]+)"/g)) {
          const rawHref = m[1];
          if (/^https?:/i.test(rawHref)) continue;
          const [targetFilePart, hash] = rawHref.split("#");
          if (!hash) continue;
          if (!targetFilePart) {
            if (!idsByFile.get(name)?.has(hash)) {
              broken.push(`docs/${folder}/${name}:${i + 1}: #${hash}`);
            }
          } else if (!targetFilePart.includes("/")) {
            const targetIds = idsByFile.get(targetFilePart);
            if (!targetIds || !targetIds.has(hash)) {
              broken.push(`docs/${folder}/${name}:${i + 1}: ${rawHref}`);
            }
          }
        }
      }
    }
    expect(broken, `Broken #anchor links in docs/${folder}`).toEqual([]);
  });
});

type Texts = Record<Key, string>;

interface FullMenu {
  /** Commands directly in the menu. */
  direct: string[];
  /** Submenu label -> the commands in it. */
  submenus: Map<string, string[]>;
}

/** The menus with one language's labels, the submenus kept apart (unlike `buildMenuMap`, where one may be left out). */
function fullMenus(texts: Texts): Map<string, FullMenu> {
  const label = (cmd: string) => normLabel(texts[`cmd.${cmd}` as Key]);
  return new Map(
    menus.map((m) => {
      const menu: FullMenu = { direct: [], submenus: new Map() };
      for (const entry of m.items) {
        if (entry === "-") continue;
        if (typeof entry === "string") menu.direct.push(label(entry));
        else menu.submenus.set(normLabel(texts[entry.sub]), entry.items.filter((i) => i !== "-").map(label));
      }
      return [normLabel(texts[m.title]), menu];
    }),
  );
}

/** The longest of `labels` that `text` starts with, when the name ends there (then punctuation or lower-case prose). */
function leadingLabel(text: string, labels: Iterable<string>): string | null {
  const found = [...labels].sort((a, b) => b.length - a.length).find((l) => text.startsWith(l));
  return found !== undefined && /^(?:…|$|[).,;:]| >|\s+[a-z0-9(])/.test(text.slice(found.length)) ? found : null;
}

/** One menu path found in an app text: how it reads, whether the menus have it, and where in the text it ends. */
interface TextPath {
  path: string;
  ok: boolean;
  end: number;
  /** The commands beside the one named (those of its submenu, or of the menu itself). */
  siblings: string[];
}

/** Every menu path in one app text of the language `texts`; a menu named in the other language is a wrong path. */
function textPaths(text: string, texts: Texts): TextPath[] {
  const own = fullMenus(texts);
  const titles = new Set(menus.flatMap((m) => [normLabel(en[m.title]), normLabel(id[m.title])]));
  const tables = tableIds(TABLE_TREE).map((table) => normLabel(texts[`tbl.${table}` as Key]));
  const out: TextPath[] = [];
  for (const m of text.matchAll(new RegExp(`(?<![\\p{L}\\p{N}])(${[...titles].join("|")}) > `, "gu"))) {
    const menu = own.get(m[1]);
    const start = m.index + m[0].length;
    const wrong = { path: text.slice(m.index, start + 40), ok: false, end: start, siblings: [] };
    const sub = menu && leadingLabel(text.slice(start), menu.submenus.keys());
    // A submenu is a step of a path, never its end.
    const at = sub ? start + sub.length + 3 : start;
    const siblings = sub ? menu!.submenus.get(sub)! : (menu?.direct ?? []);
    const command = (!sub || text.startsWith(" > ", at - 3)) && leadingLabel(text.slice(at), siblings);
    if (!command) {
      out.push(wrong);
      continue;
    }
    let end = at + command.length;
    if (text.startsWith(" > ", end)) {
      // Only the Tables window has named parts: its tables.
      const table = command === normLabel(texts["cmd.tables"]) && leadingLabel(text.slice(end + 3), tables);
      if (!table) {
        out.push(wrong);
        continue;
      }
      end += 3 + table.length;
    }
    out.push({ path: text.slice(m.index, end), ok: true, end, siblings });
  }
  return out;
}

function tableIds(groups: readonly TableGroup[]): TableId[] {
  return groups.flatMap((g) => g.items.flatMap((it) => (typeof it === "string" ? [it] : tableIds([it]))));
}

describe.each([
  { lang: "English", texts: en as Texts, or: "or", old: ["Define > Spring Properties", "Define > Frame Sections", "Definisi > Material", "Define > Load Patterns > Wind Loads"] },
  { lang: "Indonesian", texts: id as Texts, or: "atau", old: ["Definisi > Properti Pegas", "Definisi > Penampang Frame", "Define > Material", "Definisi > Pola Beban > Beban Angin"] },
])("menu paths in the app's own texts: $lang", ({ texts, or, old }) => {
  it("every path in a hint, message or note is one of the real menus, written in full", () => {
    const found = (Object.entries(texts) as [Key, string][]).flatMap(([key, text]) => textPaths(text, texts).map((p) => ({ key, ...p })));
    expect(found.length).toBeGreaterThan(50);
    expect(found.filter((p) => !p.ok).map((p) => `${p.key}: ${p.path}`)).toEqual([]);
  });

  it("the check refuses a path without its submenu, in the other language, or below a window without named parts", () => {
    for (const path of old) expect(textPaths(path, texts).map((p) => p.ok), path).toEqual([false]);
  });

  it("every read-only note names its window by real menu paths only, or the Properties panel", () => {
    const notes = (Object.entries(texts) as [Key, string][]).filter(([key]) => key.startsWith("tbl.ro.win."));
    expect(notes.length).toBeGreaterThan(5);
    const wrong = notes.filter(([key, text]) => {
      if (key === "tbl.ro.win.links") return !text.includes(normLabel(texts["side.properties"]));
      const paths = textPaths(text, texts);
      if (!paths.length || paths.some((p) => !p.ok) || !text.startsWith(paths[0].path)) return true;
      // Between and after the paths: nothing, or "or" with another window of the same submenu.
      const rest = paths.reduce((t, p) => t.replace(p.path, ""), text);
      const others = paths.flatMap((p) => p.siblings).map((l) => ` ${or} ${l}`);
      return !(rest === "" || rest === ` ${or} ` || others.includes(rest));
    });
    expect(wrong.map(([key, text]) => `${key}: ${text}`)).toEqual([]);
  });
});
