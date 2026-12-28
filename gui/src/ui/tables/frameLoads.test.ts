// Places in the Frame Loads table: distances from end i in the units shown, on a frame of 6 m.

import { afterEach, describe, expect, it } from "vitest";
import { runCommand } from "../../commands/registry";
import { setLang, t, type Lang } from "../../i18n";
import { EditError, setFrameLoads, type FrameLoadSpec } from "../../model/ops";
import { normalizeModel } from "../../model/io/normalize";
import { applyTableChange } from "../../model/tables/apply";
import { diffTable } from "../../model/tables/diff";
import { frameLoadsTableDef as def } from "../../model/tables/loads";
import type { TableChange } from "../../model/tables/types";
import type { FrameLoad, Model } from "../../model/types";
import { useStore } from "../../state/store";
import { unitFormat, modelUnits } from "../../units/display";
import type { UnitSystem } from "../../units/units";
import { applyCellEdit, buildEditRows, columnHeader, formatCellDisplay, type EditGridRow } from "./editHelpers";
import { applyPasteBlock, formatCopyTsv } from "./paste";
import { buildTable } from "./tableData";
import { exportEditableSheet, planWorkbookImport } from "./xlsxImport";

const third = 1 / 3;
const LOADS: FrameLoad[] = [
  { type: "uniform", frame: "F1", dir: "Z", w: -5 },
  { type: "uniform", frame: "F1", dir: "Z", w: -4, from: 0, to: 3 },
  { type: "trapezoidal", frame: "F1", dir: "Z", w1: -2, w2: -6, from: third, to: 1 },
  { type: "point", frame: "F1", dir: "Z", p: -9, at: 4.5 },
];

const model = (units: UnitSystem = "SI", loads = LOADS): Model =>
  normalizeModel({
    units: { force: "kN", length: "m" },
    gui: { units },
    nodes: [{ id: "1", x: 1, y: 0, z: 0 }, { id: "2", x: 7, y: 0, z: 0 }, { id: "3", x: 1, y: 4, z: 0 }],
    materials: [{ id: "S", type: "steel", E: 200e6, nu: 0.3 }],
    sections: [{ id: "B", A: 0.01, I33: 1e-4, I22: 1e-5, J: 1e-6 }],
    frames: [
      { id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "B" },
      { id: "F2", type: "frame", nodes: ["1", "3"], material: "S", section: "B" },
    ],
    load_patterns: [{ id: "D", type: "dead", node_loads: [], frame_loads: structuredClone(loads), area_loads: [] }],
  });
const loadsOf = (m: Model) => m.load_patterns[0].frame_loads;
const col = (field: string) => def.columns.find((c) => c.field === field)!;
const type = (m: Model, rows: EditGridRow[], row: number, field: string, text: string) => applyCellEdit(rows, row, col(field), text, modelUnits(m));
const changeOf = (m: Model, rows: EditGridRow[]): TableChange => diffTable(def, def.rows(m), rows);

/** The loads after the edits typed into the grid, or the errors ("row field: text"). */
function after(m: Model, ...edits: [row: number, field: string, text: string][]): FrameLoad[] | string[] {
  const rows = edits.reduce((r, [row, field, text]) => type(m, r, row, field, text), buildEditRows(def, m));
  const res = applyTableChange(m, changeOf(m, rows));
  return res.ok ? loadsOf(res.model) : res.errors.map((e) => `${e.key.replace("D\x00", "")} ${e.field}: ${e.message}`);
}
const withLoad = (i: number, load: FrameLoad) => LOADS.map((l, k) => (k === i ? load : l));

afterEach(() => setLang("en"));

describe("places in the Frame Loads table", () => {
  it("are shown as distances with their unit, in the grid and in the read-only table, a missing one empty", () => {
    const shown = (units: UnitSystem) => {
      const m = model(units);
      const U = modelUnits(m);
      const grid = def.rows(m).map((r) => ["from", "to"].map((f) => formatCellDisplay(r.values[f], col(f), U)));
      const table = buildTable("frameLoads", { model: m, results: null, cases: [], heads: [], patterns: null, U });
      expect(table.head.slice(-2)).toEqual(["from", "to"].map((f) => columnHeader(col(f), U)));
      expect(table.rows.map((r) => r.slice(-2).map((v) => (typeof v === "number" ? U.show(v, "distance") : v)))).toEqual(grid);
      return [table.head.slice(-2), ...grid];
    };
    expect(shown("SI")).toEqual([["From (m)", "To (m)"], ["", ""], ["0", "3"], ["0.333333333333", "1"], ["4.5", ""]]);
    expect(shown("US")).toEqual([["From (ft)", "To (ft)"], ["", ""], ["0", "9.84251968504"], ["1.09361329834", "3.28083989501"], ["14.7637795276", ""]]);
    setLang("id");
    expect(shown("SI")[0]).toEqual(["Dari (m)", "Sampai (m)"]);
  });

  it.each(["SI", "US"] as const)("keep their numbers to the last digit when another field is edited (%s)", (units) => {
    const m = model(units);
    const w = (kNm: number) => modelUnits(m).show(kNm, "forcePerLength");
    expect(after(m, [0, "dir", "X"], [1, "dir", "X"], [2, "dir", "X"], [3, "dir", "X"])).toEqual(LOADS.map((l) => ({ ...l, dir: "X" })));
    // The start written as 0 in the file, the end at 1 m, a third of a metre: all as they were.
    const got = after(m, [1, "w", w(-8)], [2, "w2", w(-7)]) as FrameLoad[];
    expect(got[1]).toEqual({ ...LOADS[1], w: expect.closeTo(-8, 9) });
    expect(got[2]).toEqual({ ...LOADS[2], w2: expect.closeTo(-7, 9) });
  });

  it("can be edited anywhere on the frame, in the units shown", () => {
    expect(after(model(), [1, "to", "4.25"])).toEqual(withLoad(1, { type: "uniform", frame: "F1", dir: "Z", w: -4, to: 4.25 }));
    expect(after(model(), [3, "from", "6"])).toEqual(withLoad(3, { type: "point", frame: "F1", dir: "Z", p: -9, at: 6 }));
    // Emptied, or typed as the frame's own end: the whole length, and nothing in the file.
    const whole = withLoad(1, { type: "uniform", frame: "F1", dir: "Z", w: -4 });
    expect(after(model(), [1, "to", ""])).toEqual(whole);
    expect(after(model(), [1, "to", "6"])).toEqual(whole);
    const ft = after(model("US"), [1, "to", "10"], [3, "from", "19.6850393701"]) as FrameLoad[];
    expect(ft[1]).toEqual({ type: "uniform", frame: "F1", dir: "Z", w: -4, to: expect.closeTo(3.048, 12) });
    expect(ft[3]).toMatchObject({ at: 6 });
  });

  it("off the frame are refused with the frame's length in the units shown, and nothing is changed", () => {
    expect(after(model(), [1, "to", "6.5"])).toEqual(["1 to: Must lie on frame F1: a distance from end i of 0 to 6 m."]);
    expect(after(model(), [1, "from", "-1"], [3, "from", "7"])).toEqual([
      "1 from: Must lie on frame F1: a distance from end i of 0 to 6 m.",
      "3 from: Must lie on frame F1: a distance from end i of 0 to 6 m.",
    ]);
    expect(after(model("US"), [3, "from", "20"])).toEqual(["3 from: Must lie on frame F1: a distance from end i of 0 to 19.6850393701 ft."]);
    expect(after(model(), [1, "from", "3"])).toEqual(["1 to: From must be less than To (an empty To is the end of the frame)."]);
    expect(after(model(), [0, "from", "6"])).toEqual(["0 from: From must be less than To (an empty To is the end of the frame)."]);
    // On another frame, 4 m long, the same distance is off it.
    expect(after(model(), [3, "frame", "F2"])).toEqual(["3 from: Must lie on frame F2: a distance from end i of 0 to 4 m."]);
    expect(after(model(), [1, "frame", "F2"])).toMatchObject({ 1: { frame: "F2", to: 3 } });
    setLang("id");
    expect(after(model(), [1, "to", "6.5"])).toEqual(["1 to: Harus berada pada batang F1: jarak dari ujung i antara 0 dan 6 m."]);
  });

  it("of a point load is never guessed: a new one, and a whole-length load made a point load, need it", () => {
    const m = model();
    const add = (values: object) => applyTableChange(m, { table: "frameLoads", set: [], add: [{ pattern: "D", frame: "F1", type: "point", dir: "Z", p: -1, ...values }], remove: [] });
    const text: Record<Lang, string> = {
      en: "A point load needs its place: its distance from end i, in the From column.",
      id: "Beban titik memerlukan letaknya: jarak dari ujung i, di kolom Dari.",
    };
    for (const lang of ["en", "id"] as const) {
      setLang(lang);
      expect(add({ from: "" })).toEqual({ ok: false, errors: [{ key: "add:0", field: "from", message: text[lang] }] });
      expect(after(m, [0, "type", "point"], [0, "p", "-3"])).toEqual([`0 from: ${text[lang]}`]);
    }
    const added = add({ from: 0 });
    expect(added.ok && loadsOf(added.model).at(-1)).toEqual({ type: "point", frame: "F1", dir: "Z", p: -1, at: 0 });
    expect(after(m, [0, "type", "point"], [0, "p", "-3"], [0, "from", "2"])).toEqual(withLoad(0, { type: "point", frame: "F1", dir: "Z", p: -3, at: 2 }));
  });

  it("follow the load form's rule", () => {
    const bare = model("SI", []);
    const row = (from: number | undefined, to: number | undefined) => {
      const r = applyTableChange(bare, { table: "frameLoads", set: [], add: [{ pattern: "D", frame: "F1", type: "uniform", dir: "Z", w: -1, from, to }], remove: [] });
      return r.ok ? loadsOf(r.model) : "refused";
    };
    const form = (from: number | undefined, to: number | undefined) => {
      try {
        return loadsOf(setFrameLoads(bare, "D", ["F1"], "uniform", { type: "uniform", dir: "Z", w: -1, from, to }, "add"));
      } catch {
        return "refused";
      }
    };
    const places = [undefined, -1, -1e-9, 0, 1e-13, 1, 3, 6 - 1e-13, 6, 6 + 1e-10, 6.001, 9];
    for (const from of places) for (const to of places) expect(row(from, to), `${from}..${to}`).toEqual(form(from, to));
  });

  it("off the frame are refused by the load form with the limits as typed: shares of the length, or a length with its unit", () => {
    const says = (units: UnitSystem, relative: boolean, spec: FrameLoadSpec) => {
      try {
        setFrameLoads(model(units), "D", ["F1"], spec.type, spec, "add", relative);
      } catch (e) {
        if (e instanceof EditError) return t(e.key, e.params as Record<string, string>);
      }
      return "";
    };
    const point: FrameLoadSpec = { type: "point", dir: "Z", p: -1, at: 7 };
    const part: FrameLoadSpec = { type: "uniform", dir: "Z", w: -1, from: 2, to: 8 };
    expect(says("SI", false, point)).toBe("Member F1: the load must lie within 0..6 m.");
    expect(says("US", false, part)).toBe("Member F1: the load must lie within 0..19.685039 ft with start < end.");
    expect(says("US", true, point)).toBe("Member F1: the load must lie within 0..1.");
    setLang("id");
    expect(says("US", false, point)).toBe("Batang F1: beban harus di dalam 0..19.685039 ft.");
    expect(says("SI", true, part)).toBe("Batang F1: beban harus di dalam 0..1 dengan awal < akhir.");
  });

  it.each(["SI", "US"] as const)("pasted from a sheet: a copied row keeps its digits, a new place is read in the unit shown (%s)", (units) => {
    const m = model(units);
    const U = modelUnits(m);
    const rows = buildEditRows(def, m);
    const all = rows.map((_, i) => i);
    const text = formatCopyTsv(def, rows, all, new Set(rows.map((r) => r.rowId)), null, U);
    const paste = (t: string) => {
      const res = applyPasteBlock(def, rows, m, U, t, 0, 0, all, 0);
      if (!res.ok) throw new Error(JSON.stringify(res.errors));
      return changeOf(m, res.rows);
    };
    expect(paste(text)).toEqual({ table: "frameLoads", set: [], add: [], remove: [] });
    // One load's end changed in the sheet, and one load written below the last.
    const lines = text.split("\n").map((l) => l.split("\t"));
    lines[3][8] = "3";
    lines.push(["D", "F1", "point", "Z", "", "", "-2", "4.5", ""]);
    const res = applyTableChange(m, paste(lines.map((l) => l.join("\t")).join("\n")));
    expect(res.ok && loadsOf(res.model)).toEqual([
      ...withLoad(2, { ...LOADS[2], from: third, to: U.read("3", "distance")! } as FrameLoad),
      { type: "point", frame: "F1", dir: "Z", p: U.read("-2", "force")!, at: U.read("4.5", "distance")! },
    ]);
  });

  it("from an Excel file are read in the unit of its units row, mm too, and an unchanged file changes nothing", () => {
    const m = model();
    for (const system of ["SI", "US"] as const) {
      const sheet = exportEditableSheet(def, "Frame Loads", m, unitFormat(system));
      expect(planWorkbookImport([sheet], m, "SI").changes).toEqual([]);
    }
    const rows = [
      ["TABLE: Frame Loads"],
      ["Load Pattern", "Frame", "Type", "Direction", "w / w1", "From", "To", "P"],
      ["", "", "", "", "kN/m", "mm", "mm", "kN"],
      ["D", "F1", "uniform", "Y", -5, 1500, 4500, ""],
      ["D", "F1", "point", "Y", "", 4500, "", -9],
    ];
    const plan = planWorkbookImport([{ name: "Frame Loads", rows }], m, "SI");
    expect(plan.sheets[0].errors).toEqual([]);
    const res = applyTableChange(m, plan.changes[0]);
    expect(res.ok && loadsOf(res.model).slice(LOADS.length)).toEqual([
      { type: "uniform", frame: "F1", dir: "Y", w: -5, from: 1.5, to: 4.5 },
      { type: "point", frame: "F1", dir: "Y", p: -9, at: 4.5 },
    ]);
  });

  it("a load changed in an exported file is read, one at a point and one per length", () => {
    const m = model();
    const sheet = exportEditableSheet(def, "Frame Loads", m, unitFormat("SI"));
    const put = (row: number, field: string, v: number) => (sheet.rows[3 + row][def.columns.findIndex((c) => c.field === field)] = v);
    put(1, "w", -8);
    put(2, "w2", -7);
    put(3, "p", -6);
    const res = applyTableChange(m, planWorkbookImport([sheet], m, "SI").changes[0]);
    expect(res.ok && loadsOf(res.model)).toEqual([LOADS[0], { ...LOADS[1], w: -8 }, { ...LOADS[2], w2: -7 }, { ...LOADS[3], p: -6 }]);
  });

  it("are undone in one step", () => {
    useStore.getState().load(model(), "loads.osab", null);
    const m = useStore.getState().model;
    const rows = type(m, type(m, buildEditRows(def, m), 1, "to", ""), 3, "from", "2");
    expect(runCommand("table.apply", changeOf(m, rows))).toBe(true);
    expect(loadsOf(useStore.getState().model)[1]).toEqual({ type: "uniform", frame: "F1", dir: "Z", w: -4 });
    expect(loadsOf(useStore.getState().model)[3]).toMatchObject({ at: 2 });
    useStore.getState().undo();
    expect(loadsOf(useStore.getState().model)).toEqual(LOADS);
  });
});
