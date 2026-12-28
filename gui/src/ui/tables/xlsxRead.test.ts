import { deflateRawSync } from "node:zlib";
import { afterEach, describe, expect, it } from "vitest";
import { setLang } from "../../i18n";
import { crc32, workbook } from "./xlsx";
import { readWorkbook } from "./xlsxRead";

/** Build a zip with deflated (method 8) entries for testing DecompressionStream support. */
function zipDeflated(files: { name: string; text: string }[]): Uint8Array {
  const enc = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const f of files) {
    const name = enc.encode(f.name);
    const raw = enc.encode(f.text);
    const comp = new Uint8Array(deflateRawSync(raw));
    const crc = crc32(raw);

    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint16(6, 0x0800, true);
    local.setUint16(8, 8, true); // deflate
    local.setUint32(14, crc, true);
    local.setUint32(18, comp.length, true);
    local.setUint32(22, raw.length, true);
    local.setUint16(26, name.length, true);
    parts.push(new Uint8Array(local.buffer), name, comp);

    const c = new DataView(new ArrayBuffer(46));
    c.setUint32(0, 0x02014b50, true);
    c.setUint16(4, 20, true);
    c.setUint16(6, 20, true);
    c.setUint16(8, 0x0800, true);
    c.setUint16(10, 8, true); // deflate
    c.setUint32(16, crc, true);
    c.setUint32(20, comp.length, true);
    c.setUint32(24, raw.length, true);
    c.setUint16(28, name.length, true);
    c.setUint32(42, offset, true);
    central.push(new Uint8Array(c.buffer), name);
    offset += 30 + name.length + comp.length;
  }
  const size = central.reduce((s, p) => s + p.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((s, p) => s + p.length, 0));
  let at = 0;
  for (const p of all) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

describe("xlsxRead", () => {
  it("reads workbooks written by xlsx.ts (stored zip, inline strings, numbers, sparse cells)", async () => {
    const bytes = workbook([
      {
        name: "Joints",
        boldRows: 3,
        rows: [
          ["TABLE: Joints"],
          ["Joint", "X", "Y", "Z", "Diaphragm"],
          ["", "m", "m", "m", ""],
          ["1", 0, 0, 0, ""],
          ["2", 4.5, -2.25, 3, "D1 & <top>"],
        ],
      },
    ]);
    const res = await readWorkbook(bytes);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.sheets).toHaveLength(1);
    expect(res.sheets[0].name).toBe("Joints");
    expect(res.sheets[0].rows[0]).toEqual(["TABLE: Joints"]);
    expect(res.sheets[0].rows[1]).toEqual(["Joint", "X", "Y", "Z", "Diaphragm"]);
    expect(res.sheets[0].rows[2]).toEqual(["", "m", "m", "m"]);
    expect(res.sheets[0].rows[3]).toEqual(["1", 0, 0, 0]);
    expect(res.sheets[0].rows[4]).toEqual(["2", 4.5, -2.25, 3, "D1 & <top>"]);
  });

  it("reads deflated zip parts, shared strings (including rich text), and formula stored values", async () => {
    const bytes = zipDeflated([
      {
        name: "xl/workbook.xml",
        text: '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Materials" sheetId="1" r:id="rId1"/></sheets></workbook>',
      },
      {
        name: "xl/_rels/workbook.xml.rels",
        text: '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>',
      },
      {
        name: "xl/sharedStrings.xml",
        text: '<sst count="3" uniqueCount="3"><si><t>Name</t></si><si><r><t>Con</t></r><r><t>crete</t></r></si><si><t>E</t></si></sst>',
      },
      {
        name: "xl/worksheets/sheet1.xml",
        text:
          '<worksheet><sheetData>' +
          '<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>2</v></c><c r="C1" t="inlineStr"><is><t>Note</t></is></c></row>' +
          '<row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"><f>30000*1000</f><v>30000000</v></c><c r="C2" t="str"><f>"OK"</f><v>OK</v></c></row>' +
          "</sheetData></worksheet>",
      },
    ]);
    const res = await readWorkbook(bytes);
    expect(res.ok).toBe(true);
    if (!res.ok) return;
    expect(res.sheets).toEqual([
      {
        name: "Materials",
        rows: [
          ["Name", "E", "Note"],
          ["Concrete", 30000000, "OK"],
        ],
      },
    ]);
  });

  it("returns an error text and never crashes on corrupt zips, missing parts, or Excel error cells", async () => {
    const r1 = await readWorkbook(new Uint8Array([1, 2, 3, 4]));
    expect(r1.ok).toBe(false);

    const r2 = await readWorkbook(new TextEncoder().encode("not a zip file at all, just plain text"));
    expect(r2.ok).toBe(false);

    const errCell = zipDeflated([
      {
        name: "xl/workbook.xml",
        text: '<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="S1" sheetId="1" r:id="rId1"/></sheets></workbook>',
      },
      {
        name: "xl/_rels/workbook.xml.rels",
        text: '<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>',
      },
      {
        name: "xl/worksheets/sheet1.xml",
        text: '<worksheet><sheetData><row r="1"><c r="A1" t="e"><v>#DIV/0!</v></c></row></sheetData></worksheet>',
      },
    ]);
    const r3 = await readWorkbook(errCell);
    expect(r3.ok).toBe(false);
    if (!r3.ok) expect(r3.error).toContain("#DIV/0!");
  });

  describe("says what is wrong with a file in the app's language", () => {
    afterEach(() => setLang("en"));
    const rels = { name: "xl/_rels/workbook.xml.rels", text: '<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>' };
    const book = { name: "xl/workbook.xml", text: '<workbook xmlns:r="r"><sheets><sheet name="S1" sheetId="1" r:id="rId1"/></sheets></workbook>' };
    const sheet = (cell: string) => ({ name: "xl/worksheets/sheet1.xml", text: `<worksheet><sheetData><row r="1">${cell}</row></sheetData></worksheet>` });
    const good = zipDeflated([book, rels, sheet('<c r="A1"><v>1</v></c>')]);
    /** The good file with its first part's packed bytes spoiled (the unpacker fails). */
    const spoiled = good.slice();
    spoiled.fill(0xff, 30 + book.name.length, 30 + book.name.length + 20);
    /** The good file with another packing method at its first part. */
    const method = good.slice();
    const at = method.findIndex((_, i) => method[i] === 0x50 && method[i + 1] === 0x4b && method[i + 2] === 1 && method[i + 3] === 2);
    method[at + 10] = 12;
    const cases: [string, Uint8Array, string, string][] = [
      ["no workbook", new TextEncoder().encode("plain text, long enough to look for a zip directory"), "not an Excel workbook", "bukan workbook Excel"],
      ["another zip", zipDeflated([{ name: "a.txt", text: "a" }]), "not an Excel workbook", "bukan workbook Excel"],
      ["spoiled bytes", spoiled, "its part xl/workbook.xml cannot be read", "bagian xl/workbook.xml tidak dapat dibaca"],
      ["packing", method, "zip method 12", "metode zip 12"],
      ["no sheets", zipDeflated([{ ...book, text: "<workbook/>" }, rels]), "has no sheets", "tidak memiliki sheet"],
      ["sheet missing", zipDeflated([book, rels]), 'sheet "S1" is missing', 'sheet "S1" tidak ada'],
      ["error cell", zipDeflated([book, rels, sheet('<c r="B1" t="e"><v>#N/A</v></c>')]), "cell B1: the cell holds an error (#N/A)", "sel B1: sel berisi kesalahan (#N/A)"],
      ["text missing", zipDeflated([book, rels, sheet('<c r="A1" t="s"><v>7</v></c>')]), "the cell's text is missing", "teks sel ini tidak ada"],
      ["cell type", zipDeflated([book, rels, sheet('<c r="A1" t="zz"><v>7</v></c>')]), 'type "zz" cannot be read', 'bertipe "zz" tidak dapat dibaca'],
    ];
    it.each(cases)("%s", async (_name, bytes, en, id) => {
      expect((await readWorkbook(good)).ok).toBe(true);
      for (const [lang, text] of [["en", en], ["id", id]] as const) {
        setLang(lang);
        const r = await readWorkbook(bytes);
        expect(r.ok ? "read" : r.error).toContain(text);
      }
    });
  });
});
