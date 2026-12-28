// Minimal Excel workbook (.xlsx) reader: supports stored and deflated zip parts (via DecompressionStream),
// shared strings, inline strings, numbers, and formulas by their stored value. Always returns a structured
// error message in the app's language on corrupt or unsupported input — never throws (STEP 23).

import { t } from "../../i18n";
import type { Cell } from "./xlsx";

export interface ReadSheet {
  name: string;
  rows: Cell[][];
}

export type ReadWorkbookResult =
  | { ok: true; sheets: ReadSheet[] }
  | { ok: false; error: string };

const dec = new TextDecoder("utf-8");

/** A problem of the file with its message for the user (any other error while reading: the file is damaged). */
class WorkbookError extends Error {}

/** Maximum total uncompressed bytes accepted from a workbook zip (100 MB safety guard). */
const MAX_UNCOMPRESSED_BYTES = 100 * 1024 * 1024;

function decodeXmlEntities(s: string): string {
  return s.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|amp|lt|gt|quot|apos);/g, (m, code: string) => {
    switch (code) {
      case "amp": return "&";
      case "lt": return "<";
      case "gt": return ">";
      case "quot": return '"';
      case "apos": return "'";
      default: {
        const n = code.startsWith("#x") ? parseInt(code.slice(2), 16) : parseInt(code.slice(1), 10);
        return Number.isFinite(n) ? String.fromCodePoint(n) : m;
      }
    }
  });
}

/** Parse attributes of an XML opening/self-closing tag string. */
function parseAttrs(tag: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  const re = /([A-Za-z0-9_:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(tag)) !== null) {
    attrs[m[1]] = decodeXmlEntities(m[2] ?? m[3] ?? "");
  }
  return attrs;
}

/** Convert Excel column letters (e.g. "A" -> 0, "AA" -> 26) to 0-based column index. */
export function parseColumnIndex(letters: string): number {
  let n = 0;
  for (let i = 0; i < letters.length; i++) {
    const code = letters.charCodeAt(i);
    const upper = code >= 97 ? code - 32 : code;
    if (upper < 65 || upper > 90) return -1;
    n = n * 26 + (upper - 64);
  }
  return n - 1;
}

function parseCellRef(ref: string): { col: number; row: number } | null {
  const m = /^([A-Za-z]+)([0-9]+)$/.exec(ref.trim());
  if (!m) return null;
  const col = parseColumnIndex(m[1]);
  const row = parseInt(m[2], 10) - 1;
  if (col < 0 || !Number.isInteger(row) || row < 0) return null;
  return { col, row };
}

const tooLarge = () => new WorkbookError(t("tbl.xl.tooLarge", { limit: MAX_UNCOMPRESSED_BYTES / (1024 * 1024) }));

async function inflateRaw(compressed: Uint8Array): Promise<Uint8Array> {
  if (typeof DecompressionStream === "undefined") {
    throw new WorkbookError(t("tbl.xl.noUnpack"));
  }
  const ds = new DecompressionStream("deflate-raw");
  const writer = ds.writable.getWriter();
  // Copy into a plain ArrayBuffer-backed Uint8Array for strict BufferSource typing.
  const copy = new Uint8Array(compressed.byteLength);
  copy.set(compressed);
  const writeDone = writer.write(copy).then(() => writer.close());
  // On damaged data both ends fail: the reading end reports it, this one must not come up as an error of its own.
  writeDone.catch(() => undefined);
  const reader = ds.readable.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > MAX_UNCOMPRESSED_BYTES) {
      await reader.cancel();
      throw tooLarge();
    }
    chunks.push(value);
  }
  await writeDone;
  const out = new Uint8Array(total);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.byteLength;
  }
  return out;
}

interface ZipEntry {
  name: string;
  method: number;
  compSize: number;
  uncompSize: number;
  localOffset: number;
}

function readZipDirectory(bytes: Uint8Array): { entries: Map<string, ZipEntry> } | { error: string } {
  if (bytes.length < 22) return { error: t("tbl.xl.notExcel") };
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  // Locate End of Central Directory (0x06054b50) scanning backward from end (max comment = 65535).
  const minPos = Math.max(0, bytes.length - 22 - 65535);
  let eocd = -1;
  for (let i = bytes.length - 22; i >= minPos; i--) {
    if (view.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) return { error: t("tbl.xl.notExcel") };

  const entryCount = view.getUint16(eocd + 10, true);
  const cdSize = view.getUint32(eocd + 12, true);
  const cdOffset = view.getUint32(eocd + 16, true);
  if (cdOffset + cdSize > bytes.length) return { error: t("tbl.xl.damaged") };

  const entries = new Map<string, ZipEntry>();
  let pos = cdOffset;
  for (let i = 0; i < entryCount; i++) {
    if (pos + 46 > bytes.length || view.getUint32(pos, true) !== 0x02014b50) {
      return { error: t("tbl.xl.damaged") };
    }
    const method = view.getUint16(pos + 10, true);
    const compSize = view.getUint32(pos + 20, true);
    const uncompSize = view.getUint32(pos + 24, true);
    const nameLen = view.getUint16(pos + 28, true);
    const extraLen = view.getUint16(pos + 30, true);
    const commentLen = view.getUint16(pos + 32, true);
    const localOffset = view.getUint32(pos + 42, true);
    if (pos + 46 + nameLen > bytes.length) {
      return { error: t("tbl.xl.damaged") };
    }
    const name = dec.decode(bytes.subarray(pos + 46, pos + 46 + nameLen)).replace(/^\/+/, "");
    entries.set(name, { name, method, compSize, uncompSize, localOffset });
    pos += 46 + nameLen + extraLen + commentLen;
  }
  return { entries };
}

async function extractEntry(bytes: Uint8Array, entry: ZipEntry): Promise<Uint8Array> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const off = entry.localOffset;
  if (off + 30 > bytes.length || view.getUint32(off, true) !== 0x04034b50) {
    throw new WorkbookError(t("tbl.xl.damagedPart", { part: entry.name }));
  }
  const nameLen = view.getUint16(off + 26, true);
  const extraLen = view.getUint16(off + 28, true);
  const dataStart = off + 30 + nameLen + extraLen;
  const dataEnd = dataStart + entry.compSize;
  if (dataEnd > bytes.length) {
    throw new WorkbookError(t("tbl.xl.damagedPart", { part: entry.name }));
  }
  if (entry.uncompSize > MAX_UNCOMPRESSED_BYTES) {
    throw tooLarge();
  }
  const slice = bytes.subarray(dataStart, dataEnd);
  if (entry.method === 0) return slice;
  if (entry.method === 8) {
    try {
      return await inflateRaw(slice);
    } catch (e) {
      // The unpacker's own errors come in the computer's words.
      throw e instanceof WorkbookError ? e : new WorkbookError(t("tbl.xl.damagedPart", { part: entry.name }));
    }
  }
  throw new WorkbookError(t("tbl.xl.method", { method: entry.method }));
}

function parseSharedStrings(xmlText: string): string[] {
  const out: string[] = [];
  const siRe = /<si(?:\s[^>]*)?>([\s\S]*?)<\/si>/g;
  const tRe = /<t(?:\s[^>]*)?>([\s\S]*?)<\/t>/g;
  let si: RegExpExecArray | null;
  while ((si = siRe.exec(xmlText)) !== null) {
    let text = "";
    tRe.lastIndex = 0;
    let tm: RegExpExecArray | null;
    while ((tm = tRe.exec(si[1])) !== null) {
      text += decodeXmlEntities(tm[1]);
    }
    out.push(text);
  }
  return out;
}

function parseWorkbookSheets(workbookXml: string, relsXml: string): { name: string; target: string }[] {
  const rels = new Map<string, string>();
  const relRe = /<Relationship\b([^>]*?)\/?>(?:<\/Relationship>)?/g;
  let rm: RegExpExecArray | null;
  while ((rm = relRe.exec(relsXml)) !== null) {
    const attrs = parseAttrs(rm[1]);
    if (attrs.Id && attrs.Target) rels.set(attrs.Id, attrs.Target);
  }

  const sheets: { name: string; target: string }[] = [];
  const sheetRe = /<sheet\b([^>]*?)\/?>(?:<\/sheet>)?/g;
  let sm: RegExpExecArray | null;
  while ((sm = sheetRe.exec(workbookXml)) !== null) {
    const attrs = parseAttrs(sm[1]);
    const name = attrs.name;
    const rId = attrs["r:id"] ?? attrs.id;
    const rawTarget = rId ? rels.get(rId) : undefined;
    if (!name || !rawTarget) continue;
    const clean = rawTarget.replace(/^\/+/, "");
    const target = clean.startsWith("xl/") ? clean : `xl/${clean.replace(/^\.\//, "")}`;
    sheets.push({ name, target });
  }
  return sheets;
}

function parseWorksheet(xmlText: string, sharedStrings: readonly string[], sheetName: string): { rows: Cell[][] } | { error: string } {
  const rows: Cell[][] = [];
  const rowRe = /<row\b([^>]*)>([\s\S]*?)<\/row>/g;
  const cellRe = /<c\b([^>]*?)(?:\/>|>([\s\S]*?)<\/c>)/g;
  const vRe = /<v(?:\s[^>]*)?>([\s\S]*?)<\/v>/;
  const tRe = /<t(?:\s[^>]*)?>([\s\S]*?)<\/t>/g;

  let nextRowIdx = 0;
  let rm: RegExpExecArray | null;
  while ((rm = rowRe.exec(xmlText)) !== null) {
    const rowAttrs = parseAttrs(rm[1]);
    const rowIdx = rowAttrs.r ? parseInt(rowAttrs.r, 10) - 1 : nextRowIdx;
    if (!Number.isInteger(rowIdx) || rowIdx < 0) continue;
    nextRowIdx = rowIdx + 1;

    while (rows.length <= rowIdx) rows.push([]);
    const row = rows[rowIdx];

    let nextColIdx = 0;
    cellRe.lastIndex = 0;
    let cm: RegExpExecArray | null;
    while ((cm = cellRe.exec(rm[2])) !== null) {
      const attrs = parseAttrs(cm[1]);
      const body = cm[2] ?? "";
      const ref = attrs.r ? parseCellRef(attrs.r) : null;
      const colIdx = ref ? ref.col : nextColIdx;
      nextColIdx = colIdx + 1;

      const type = attrs.t ?? "";
      let val: Cell | null = null;

      if (type === "e") {
        const errCode = vRe.exec(body)?.[1] ?? "error";
        return { error: t("tbl.xl.cellError", { sheet: sheetName, cell: attrs.r ?? `R${rowIdx + 1}C${colIdx + 1}`, error: decodeXmlEntities(errCode) }) };
      } else if (type === "inlineStr") {
        let text = "";
        tRe.lastIndex = 0;
        let tm: RegExpExecArray | null;
        while ((tm = tRe.exec(body)) !== null) text += decodeXmlEntities(tm[1]);
        val = text;
      } else if (type === "s") {
        const vm = vRe.exec(body);
        if (vm) {
          const idx = parseInt(vm[1].trim(), 10);
          if (!Number.isInteger(idx) || idx < 0 || idx >= sharedStrings.length) {
            return { error: t("tbl.xl.missingText", { sheet: sheetName, cell: attrs.r ?? `R${rowIdx + 1}C${colIdx + 1}` }) };
          }
          val = sharedStrings[idx];
        }
      } else if (type === "str") {
        const vm = vRe.exec(body);
        val = vm ? decodeXmlEntities(vm[1]) : "";
      } else if (type === "b") {
        const vm = vRe.exec(body);
        val = vm && vm[1].trim() === "1" ? "TRUE" : "FALSE";
      } else if (type === "" || type === "n") {
        const vm = vRe.exec(body);
        if (vm) {
          const raw = vm[1].trim();
          if (raw !== "") {
            const num = Number(raw);
            val = Number.isFinite(num) ? num : decodeXmlEntities(raw);
          }
        }
      } else {
        return { error: t("tbl.xl.cellType", { sheet: sheetName, cell: attrs.r ?? `R${rowIdx + 1}C${colIdx + 1}`, type }) };
      }

      if (val !== null) {
        while (row.length < colIdx) row.push("");
        row[colIdx] = val;
      }
    }
  }
  return { rows };
}

/** Read an `.xlsx` workbook from raw bytes. Never throws; returns `{ ok: false, error }` on any problem. */
export async function readWorkbook(bytes: Uint8Array): Promise<ReadWorkbookResult> {
  try {
    const dir = readZipDirectory(bytes);
    if ("error" in dir) return { ok: false, error: dir.error };
    const { entries } = dir;

    const wbEntry = entries.get("xl/workbook.xml");
    const relsEntry = entries.get("xl/_rels/workbook.xml.rels");
    if (!wbEntry || !relsEntry) {
      return { ok: false, error: t("tbl.xl.notExcel") };
    }

    const wbXml = dec.decode(await extractEntry(bytes, wbEntry));
    const relsXml = dec.decode(await extractEntry(bytes, relsEntry));
    const sheetRefs = parseWorkbookSheets(wbXml, relsXml);
    if (!sheetRefs.length) {
      return { ok: false, error: t("tbl.xl.noSheets") };
    }

    let sharedStrings: string[] = [];
    const ssEntry = entries.get("xl/sharedStrings.xml");
    if (ssEntry) {
      sharedStrings = parseSharedStrings(dec.decode(await extractEntry(bytes, ssEntry)));
    }

    const sheets: ReadSheet[] = [];
    for (const ref of sheetRefs) {
      const entry = entries.get(ref.target);
      if (!entry) {
        return { ok: false, error: t("tbl.xl.missingSheet", { sheet: ref.name }) };
      }
      const xmlText = dec.decode(await extractEntry(bytes, entry));
      const parsed = parseWorksheet(xmlText, sharedStrings, ref.name);
      if ("error" in parsed) return { ok: false, error: parsed.error };
      sheets.push({ name: ref.name, rows: parsed.rows });
    }
    return { ok: true, sheets };
  } catch (e) {
    return { ok: false, error: e instanceof WorkbookError ? e.message : t("tbl.xl.damaged") };
  }
}
