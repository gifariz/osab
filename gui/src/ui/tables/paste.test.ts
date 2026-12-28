import { describe, expect, it } from "vitest";
import { normalizeModel } from "../../model/io/normalize";
import { frameSectionsTableDef } from "../../model/tables/frameSections";
import { jointsTableDef } from "../../model/tables/joints";
import { materialsTableDef } from "../../model/tables/materials";
import { unitFormat } from "../../units/display";
import { buildEditRows } from "./editHelpers";
import { applyPasteBlock, detectBlockNumberStyle, formatCopyTsv, parsePasteBlock, parsePastedNumber, parseTsv } from "./paste";

const SI = unitFormat("SI");

describe("paste.ts (STEP 13)", () => {
  it("parses TSV with CRLF/LF and quoted cells", () => {
    const rows = parseTsv('A\t"B\tC"\r\n1\t2\r\n');
    expect(rows).toEqual([
      ["A", "B\tC"],
      ["1", "2"],
    ]);
  });

  it("skips a leading header row in English or Indonesian", () => {
    const enText = "Joint\tX (m)\tY (m)\tZ (m)\n1\t2.5\t0\t3\n";
    const enRes = parsePasteBlock(enText, jointsTableDef.columns, SI);
    expect(enRes.skippedHeader).toBe(true);
    expect(enRes.errors).toEqual([]);
    expect(enRes.rows).toEqual([["1", 2.5, 0, 3]]);

    const idText = "Joint\tX (m)\tY (m)\tZ (m)\tDiafragma\n2\t4,5\t0\t3\tD1\n";
    const idRes = parsePasteBlock(idText, jointsTableDef.columns, SI);
    expect(idRes.skippedHeader).toBe(true);
    expect(idRes.errors).toEqual([]);
    expect(idRes.rows).toEqual([["2", 4.5, 0, 3, "D1"]]);

    const matId = "Material\tTipe\tE (MPa)\nS1\tsteel\t200000\n";
    const matRes = parsePasteBlock(matId, materialsTableDef.columns, SI);
    expect(matRes.skippedHeader).toBe(true);
    expect(matRes.errors).toEqual([]);
    expect(matRes.rows[0][0]).toBe("S1");
    expect(matRes.rows[0][2]).toBeCloseTo(200_000_000, 6); // MPa -> kPa
  });

  it("refuses ambiguous 1.234 and 1,234 when the block does not decide the decimal separator", () => {
    const cols = jointsTableDef.columns.slice(1, 4); // x, y, z
    const resDot = parsePasteBlock("1.234\t2\t3\n", cols, SI);
    expect(resDot.style).toBe("unknown");
    expect(resDot.errors.length).toBe(1);
    expect(resDot.errors[0]).toMatchObject({ rowOffset: 0, colOffset: 0, field: "x" });

    const resComma = parsePasteBlock("1,234\t2\t3\n", cols, SI);
    expect(resComma.style).toBe("unknown");
    expect(resComma.errors.length).toBe(1);
    expect(resComma.errors[0]).toMatchObject({ rowOffset: 0, colOffset: 0, field: "x" });
  });

  it("resolves 1.234 and 1,234 when the rest of the block decides dot vs comma style", () => {
    const cols = jointsTableDef.columns.slice(1, 4); // x, y, z

    // Dot-decimal block (2.5 decides dot)
    const dotBlock = parsePasteBlock("1.234\t1,234\t2.5\n", cols, SI);
    expect(dotBlock.style).toBe("dot");
    expect(dotBlock.errors).toEqual([]);
    expect(dotBlock.rows).toEqual([[1.234, 1234, 2.5]]);

    // Comma-decimal block (2,5 decides comma)
    const commaBlock = parsePasteBlock("1,234\t1.234\t2,5\n", cols, SI);
    expect(commaBlock.style).toBe("comma");
    expect(commaBlock.errors).toEqual([]);
    expect(commaBlock.rows).toEqual([[1.234, 1234, 2.5]]);
  });

  it("handles mixed blocks by refusing ambiguous tokens while parsing unambiguous ones", () => {
    expect(detectBlockNumberStyle(["1.5", "2,5"])).toBe("mixed");
    const amb = parsePastedNumber("1.234", "mixed");
    expect(amb.ok).toBe(false);
    expect(parsePastedNumber("0.123", "unknown")).toEqual({ ok: true, value: 0.123 });
    expect(parsePastedNumber("0,123", "unknown")).toEqual({ ok: true, value: 0.123 });
    expect(parsePastedNumber("1,234.56", "unknown")).toEqual({ ok: true, value: 1234.56 });
    expect(parsePastedNumber("1.234,56", "unknown")).toEqual({ ok: true, value: 1234.56 });
  });

  it("formats copy TSV with headings when whole rows are selected, or active cell otherwise", () => {
    const m = normalizeModel({
      units: { force: "kN", length: "m" },
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 5, y: 0, z: 3 },
      ],
    });
    const rows = buildEditRows(jointsTableDef, m);
    const withHead = formatCopyTsv(jointsTableDef, rows, [0, 1], new Set(["2"]), null, SI);
    expect(withHead.split("\n")).toEqual(["Joint\tX (m)\tY (m)\tZ (m)\tDiaphragm", "2\t5\t0\t3\t"]);

    const single = formatCopyTsv(jointsTableDef, rows, [0, 1], new Set(), { viewIdx: 1, colIdx: 1 }, SI);
    expect(single).toBe("5");
  });

  it("pastes from selected cell, adds rows past the end, and refuses read-only cells with reason", () => {
    const m = normalizeModel({
      units: { force: "kN", length: "m" },
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 5, y: 0, z: 3 },
      ],
      sections: [
        { id: "REC", shape: { kind: "rect", b: 0.3, h: 0.5 }, A: 0.15, I33: 3.125e-3, I22: 1.125e-3, J: 1e-3 },
      ],
    });
    const jRows = buildEditRows(jointsTableDef, m);
    const res = applyPasteBlock(jointsTableDef, jRows, m, SI, "2\t6.5\t0\t3\n3\t10\t0\t3\n", 1, 0, [0, 1], 0);
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.rows.length).toBe(3);
      expect(res.rows[1].values.x).toBeCloseTo(6.5, 6);
      expect(res.rows[2].key).toBeNull();
      expect(res.rows[2].values).toMatchObject({ name: "3", x: 10, y: 0, z: 3 });
    }

    // Read-only cell ("shape") in frame sections refuses the paste with reason
    const sRows = buildEditRows(frameSectionsTableDef, m);
    const shapeColIdx = frameSectionsTableDef.columns.findIndex((c) => c.field === "shape");
    const roRes = applyPasteBlock(frameSectionsTableDef, sRows, m, SI, "Rect\n", 0, shapeColIdx, [0], 0);
    expect(roRes.ok).toBe(false);
    if (!roRes.ok) {
      expect(roRes.errors.length).toBe(1);
      expect(roRes.errors[0].field).toBe("shape");
      expect(roRes.errors[0].message).toContain("read-only");
    }
  });
});
