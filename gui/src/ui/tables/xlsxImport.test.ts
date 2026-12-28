import { describe, expect, it } from "vitest";
import { applyCommand } from "../../commands/registry";
import { normalizeModel } from "../../model/io/normalize";
import { isEmptyChange } from "../../model/tables/diff";
import { allTableDefs, getTableDef } from "../../model/tables/registry";
import type { ColumnDef } from "../../model/tables/types";
import type { Model } from "../../model/types";
import { setLang } from "../../i18n";
import { unitFormat } from "../../units/display";
import { columnHeader } from "./editHelpers";
import { workbook } from "./xlsx";
import { MAX_IMPORT_BYTES, columnNames, exportEditableSheet, matchColumns, planWorkbookImport } from "./xlsxImport";
import { readWorkbook } from "./xlsxRead";

function richModel(): Model {
  return normalizeModel({
    format: 3,
    materials: [{ id: "CONC", E: 30e6, nu: 0.2, rho: 2.4 }],
    sections: [{ id: "B1", A: 0.12, I33: 1.6e-3, I22: 0.9e-3, J: 2e-4, depth: 0.4, width: 0.3 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 4.5, y: 0, z: 3.2 },
    ],
    supports: [{ node: "1", fix: "fixed" }],
    frames: [{ id: "F1", nodes: ["1", "2"], section: "B1", material: "CONC", type: "frame", angle: 15 }],
    load_patterns: [{ id: "DEAD", type: "dead", self_weight: 1, node_loads: [{ node: "2", fz: -10 }], frame_loads: [], area_loads: [] }],
    load_cases: [{ id: "DEAD", type: "linear-static", loads: [{ pattern: "DEAD", scale: 1 }] }],
    load_combinations: [{ id: "ULS", type: "linear-add", items: [{ case: "DEAD", scale: 1.4 }] }],
  });
}

describe("xlsxImport", () => {
  it("round-trips exported editable tables with an empty change to the bit", async () => {
    const m = richModel();
    const U = unitFormat("SI");
    const ids = ["materials", "joints", "frames", "restraints", "loadPatterns", "jointLoads", "loadCases", "loadCombinations"];
    const sheets = ids.map((id) => exportEditableSheet(getTableDef(id)!, id, m, U));
    const bytes = workbook(sheets);
    const read = await readWorkbook(bytes);
    expect(read.ok).toBe(true);
    if (!read.ok) return;

    const plan = planWorkbookImport(read.sheets, m, "SI", "delete");
    expect(plan.hasErrors).toBe(false);
    expect(plan.changes).toEqual([]);
    for (const s of plan.sheets) {
      expect(s.errors).toEqual([]);
      expect(s.change).not.toBeNull();
      expect(isEmptyChange(s.change!)).toBe(true);
    }
  });

  it("finds every column of every editable table under its own heading, in both languages", () => {
    const U = unitFormat("SI");
    for (const lang of ["en", "id"] as const) {
      setLang(lang);
      for (const def of allTableDefs()) {
        const fields = def.columns.map((c) => c.field);
        const found = (head: (string | number)[]) => {
          const { matched, unclear } = matchColumns(def, head);
          expect(unclear, `${def.id} ${lang}`).toEqual([]);
          return matched.map((c) => c.col.field);
        };
        expect(found(exportEditableSheet(def, def.id, richModel(), U).rows[1]), `${def.id} ${lang}`).toEqual(fields);
        expect(found(def.columns.map((c) => columnHeader(c, U))), `${def.id} ${lang}, as shown`).toEqual(fields);
        expect(found(fields), `${def.id}, fields`).toEqual(fields);
      }
    }
    setLang("en");
  });

  it("no two columns of a table differ in upper and lower case only", () => {
    const pairs = allTableDefs().flatMap((def) =>
      def.columns.flatMap((a, i) => {
        const names = new Set([...columnNames(a)].map((n) => n.toLowerCase()));
        return def.columns.slice(i + 1).filter((b) => [...columnNames(b)].some((n) => names.has(n.toLowerCase()))).map((b) => [def.id, a.field, b.field]);
      }),
    );
    // A pair here needs a test that both are exported and read.
    expect(pairs).toEqual([]);
  });

  it("a heading that fits two columns but for upper and lower case is an error with their names, not a guess", () => {
    const def = getTableDef("frameLoads")!;
    const columns = def.columns as ColumnDef[];
    const m = richModel();
    const plan = (...heads: string[]) => planWorkbookImport([{ name: "Frame Loads", rows: [["TABLE: Frame Loads"], ["Load Pattern", ...heads], [], ["DEAD", ...heads.map(() => 1)]] }], m, "SI").sheets[0];
    const fields = (...heads: string[]) => matchColumns(def, heads).matched.map((c) => c.col.field);
    columns.push({ field: "low", label: "Ab", kind: "number" }, { field: "high", label: "AB", kind: "number" });
    try {
      expect(plan("ab")).toMatchObject({ change: null, errors: ['Sheet "Frame Loads", column "ab": it could be "Ab", "AB". Write the heading exactly, upper and lower case too.'] });
      setLang("id");
      expect(plan("aB").errors).toEqual(['Lembar "Frame Loads", kolom "aB": bisa berarti "Ab", "AB". Tulis judul kolomnya persis, termasuk huruf besar dan kecilnya.']);
      // Written exactly, wherever it stands, it leaves one column for the other heading; one written twice is read once.
      expect(fields("Ab", "AB")).toEqual(["low", "high"]);
      expect(fields("ab", "AB")).toEqual(["low", "high"]);
      expect(fields("AB", "AB")).toEqual(["high"]);
      expect(fields("P", "P")).toEqual(["p"]);
      expect(fields("FRAME", "W2")).toEqual(["frame", "w2"]);
    } finally {
      columns.splice(-2);
      setLang("en");
    }
  });

  it("matches Indonesian sheet/column names in any order, converts units, and keeps missing columns", async () => {
    const m = richModel();
    const bytes = workbook([
      {
        name: "Joint",
        rows: [
          ["TABLE: Joint"],
          ["Z", "Joint", "X"], // reordered, Y and Diaphragm omitted!
          ["mm", "", "mm"], // mm instead of m
          [3500, "2", 5000],
        ],
      },
    ]);
    const read = await readWorkbook(bytes);
    expect(read.ok).toBe(true);
    if (!read.ok) return;

    // Default missingRows="leave": joint "1" is not deleted, and Y/Diaphragm on joint "2" stay untouched.
    const planLeave = planWorkbookImport(read.sheets, m, "SI", "leave");
    expect(planLeave.hasErrors).toBe(false);
    expect(planLeave.changes).toHaveLength(1);
    expect(planLeave.changes[0]).toEqual({
      table: "joints",
      set: [{ key: "2", values: { x: 5, z: 3.5 } }],
      add: [],
      remove: [],
    });

    // With missingRows="delete": joint "1" is scheduled for deletion.
    const planDelete = planWorkbookImport(read.sheets, m, "SI", "delete");
    expect(planDelete.changes[0].remove).toEqual(["1"]);
  });

  /** Beam loads on F1 and F2, and a file of the table's rows `keep` after `edit`. */
  async function loadsFile(keep: (rows: (string | number)[][]) => (string | number)[][], missing: "leave" | "delete" = "leave") {
    const m = richModel();
    m.nodes.push({ id: "3", x: 9, y: 0, z: 3.2 });
    m.frames.push({ ...m.frames[0], id: "F2", nodes: ["2", "3"] });
    m.load_patterns[0].frame_loads = [
      { type: "uniform", frame: "F1", dir: "Z", w: -5 },
      { type: "uniform", frame: "F2", dir: "Z", w: -7.3 },
      { type: "uniform", frame: "F2", dir: "Y", w: 2 },
    ];
    const def = getTableDef("frameLoads")!;
    const sheet = exportEditableSheet(def, "frameLoads", m, unitFormat("SI"));
    const rows = sheet.rows as (string | number)[][];
    const read = await readWorkbook(workbook([{ ...sheet, rows: [...rows.slice(0, 3), ...keep(rows.slice(3))] }]));
    if (!read.ok) throw new Error(read.error);
    const plan = planWorkbookImport(read.sheets, m, "SI", missing);
    const after = plan.hasErrors ? m : applyCommand(m, "table.applyMany", { changes: plan.changes });
    const loads = after.load_patterns[0].frame_loads!.map((l) => `${l.frame} ${l.dir} ${l.type === "uniform" ? l.w : ""}`);
    return { plan, loads };
  }

  it("a load row taken out of the file leaves the others as they are", async () => {
    const { plan, loads } = await loadsFile((r) => [r[0], r[2]]);
    expect(plan.changes).toEqual([]);
    expect(loads).toEqual(["F1 Z -5", "F2 Z -7.3", "F2 Y 2"]);
    expect((await loadsFile((r) => [r[0], r[2]], "delete")).loads).toEqual(["F1 Z -5", "F2 Y 2"]);
  });

  it("a file with only new load rows adds them", async () => {
    const { plan, loads } = await loadsFile((r) => [r[0].map((c) => (c === "Z" ? "X" : c))]);
    expect(plan.sheets[0]).toMatchObject({ changed: 0, added: 1, deleted: 0 });
    expect(loads).toEqual(["F1 Z -5", "F2 Z -7.3", "F2 Y 2", "F1 X -5"]);
  });

  it("an edited load row changes its own row, also with others taken out or in another order", async () => {
    const edit = (r: (string | number)[]) => r.map((c) => (typeof c === "number" && Math.abs(c + 7.3) < 1e-9 ? -8 : c));
    for (const keep of [(r: (string | number)[][]) => [edit(r[1])], (r: (string | number)[][]) => [r[2], edit(r[1]), r[0]]])
      expect((await loadsFile(keep)).loads).toEqual(["F1 Z -5", "F2 Z -8", "F2 Y 2"]);
  });

  it("a load row that could stand for two rows is an error, not a guess", async () => {
    const twice = (r: (string | number)[][]) => [r[0].map((c) => (typeof c === "number" ? -6 : c))];
    const m = richModel();
    m.load_patterns[0].frame_loads = [
      { type: "uniform", frame: "F1", dir: "Z", w: -5 },
      { type: "uniform", frame: "F1", dir: "Z", w: -7 },
    ];
    const sheet = exportEditableSheet(getTableDef("frameLoads")!, "frameLoads", m, unitFormat("SI"));
    const rows = sheet.rows as (string | number)[][];
    const plan = planWorkbookImport([{ name: "frameLoads", rows: [...rows.slice(0, 3), ...twice(rows.slice(3))] }], m, "SI", "leave");
    expect(plan.hasErrors).toBe(true);
    expect(plan.sheets[0].errors[0]).toMatch(/row 4/);
  });

  it("reports an error on an unknown unit in the units row", async () => {
    const m = richModel();
    const bytes = workbook([
      {
        name: "Joints",
        rows: [
          ["TABLE: Joints"],
          ["Joint", "X"],
          ["", "furlongs"],
          ["1", 2],
        ],
      },
    ]);
    const read = await readWorkbook(bytes);
    expect(read.ok).toBe(true);
    if (!read.ok) return;

    const plan = planWorkbookImport(read.sheets, m, "SI", "leave");
    expect(plan.hasErrors).toBe(true);
    expect(plan.sheets[0].errors[0]).toMatch(/furlongs/);
  });

  it("applies multi-table import via table.applyMany and measures large workbook import speed", async () => {
    const m = richModel();
    const bytes = workbook([
      {
        name: "Materials",
        rows: [["TABLE: Materials"], ["Name", "E"], ["", "MPa"], ["CONC", 32000]],
      },
      {
        name: "Joints",
        rows: [["TABLE: Joints"], ["Joint", "X"], ["", "m"], ["2", 6]],
      },
    ]);
    const read = await readWorkbook(bytes);
    expect(read.ok).toBe(true);
    if (!read.ok) return;
    const plan = planWorkbookImport(read.sheets, m, "SI", "leave");
    expect(plan.hasErrors).toBe(false);
    expect(plan.changes).toHaveLength(2);
    const next = applyCommand(m, "table.applyMany", { changes: plan.changes });
    expect(next.materials[0].E).toBe(32000000);
    expect(next.nodes.find((n) => n.id === "2")?.x).toBe(6);

    // Measure large workbook (10,000 joints) to ground MAX_IMPORT_BYTES (10 MB).
    const bigNodes = Array.from({ length: 10000 }, (_, i) => ({ id: String(i + 1), x: i * 0.5, y: 0, z: 0 }));
    const bigModel = normalizeModel({ format: 3, materials: [], sections: [], nodes: bigNodes, frames: [], load_patterns: [], load_cases: [], load_combinations: [] });
    const bigSheet = exportEditableSheet(getTableDef("joints")!, "Joints", bigModel, unitFormat("SI"));
    const bigBytes = workbook([bigSheet]);
    const t0 = performance.now();
    const bigRead = await readWorkbook(bigBytes);
    expect(bigRead.ok).toBe(true);
    if (!bigRead.ok) return;
    const bigPlan = planWorkbookImport(bigRead.sheets, bigModel, "SI", "leave");
    const elapsedMs = performance.now() - t0;
    console.log(`[STEP 25 measure] 10,000 joints xlsx: ${(bigBytes.byteLength / (1024 * 1024)).toFixed(2)} MB parsed+planned in ${elapsedMs.toFixed(1)} ms (guard limit: ${(MAX_IMPORT_BYTES / (1024 * 1024)).toFixed(0)} MB)`);
    expect(bigPlan.hasErrors).toBe(false);
    expect(bigPlan.changes).toEqual([]);
    expect(elapsedMs).toBeLessThan(5000);
  });
});
