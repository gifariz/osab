import { describe, expect, it } from "vitest";
import { normalizeModel } from "../../model/io/normalize";
import { diffTable } from "../../model/tables/diff";
import { jointsTableDef } from "../../model/tables/joints";
import { unitFormat } from "../../units/display";
import { addBlankRow, applyCellEdit, buildEditRows, fillDownColumn, formatCellDisplay, toggleDeleteRows } from "./editHelpers";

describe("EditGrid helpers (SI and US units, untouched precision)", () => {
  it("converts edited cells in SI and US units while keeping untouched cells' exact base digits", () => {
    const m = normalizeModel({});
    // Use coordinates with many digits so rounding in display would alter them if untouched cells were rewritten.
    const exactX = 3.14159265358979;
    const exactY = 2.71828182845904;
    m.nodes = [{ id: "1", x: exactX, y: exactY, z: 0 }];

    // SI units (distance = m)
    const si = unitFormat("SI");
    const rowsSi = buildEditRows(jointsTableDef, m);
    const colY = jointsTableDef.columns.find((c) => c.field === "y")!;
    const editedSi = applyCellEdit(rowsSi, 0, colY, "5.5", si);
    const chSi = diffTable(jointsTableDef, jointsTableDef.rows(m), editedSi);
    expect(chSi.set).toEqual([{ key: "1", values: { y: 5.5 } }]);
    // X was untouched -> still exact original value, omitted from `set`
    expect(editedSi[0].values.x).toBe(exactX);
    expect(editedSi[0].touched.has("x")).toBe(false);

    // US units (distance = ft, 1 ft = 0.3048 m)
    const us = unitFormat("US");
    const rowsUs = buildEditRows(jointsTableDef, m);
    expect(Number(formatCellDisplay(exactX, jointsTableDef.columns[1], us))).toBeCloseTo(exactX / 0.3048, 3);
    const editedUs = applyCellEdit(rowsUs, 0, colY, "10", us);
    const chUs = diffTable(jointsTableDef, jointsTableDef.rows(m), editedUs);
    expect(chUs.set.length).toBe(1);
    expect(chUs.set[0].key).toBe("1");
    expect(Object.keys(chUs.set[0].values)).toEqual(["y"]);
    expect(chUs.set[0].values.y as number).toBeCloseTo(3.048, 9);
    // Untouched X still holds all its original digits!
    expect(editedUs[0].values.x).toBe(exactX);
  });

  it("does not mark a cell touched if committed with unchanged display text", () => {
    const m = normalizeModel({});
    m.nodes = [{ id: "1", x: 3.14159265358979, y: 0, z: 0 }];
    const us = unitFormat("US");
    const rows = buildEditRows(jointsTableDef, m);
    const colX = jointsTableDef.columns[1];
    const shown = formatCellDisplay(rows[0].values.x, colX, us);
    const after = applyCellEdit(rows, 0, colX, shown, us);
    expect(after[0].touched.size).toBe(0);
    expect(after[0].values.x).toBe(3.14159265358979);
  });

  it("supports adding rows, deleting selected rows, and filling a column down", () => {
    const m = normalizeModel({});
    m.diaphragms = [{ id: "D1" }];
    m.nodes = [
      { id: "1", x: 0, y: 0, z: 0, diaphragm: "D1" },
      { id: "2", x: 5, y: 0, z: 0 },
      { id: "3", x: 10, y: 0, z: 0 },
    ];
    let rows = buildEditRows(jointsTableDef, m);
    rows = addBlankRow(jointsTableDef, rows, 0);
    expect(rows.length).toBe(4);
    expect(rows[3].key).toBeNull();

    // Fill diaphragm down from row 1 to rows 2 and 3
    rows = fillDownColumn(jointsTableDef, rows, new Set(["1", "2", "3"]), "diaphragm", m);
    expect(rows[1].values.diaphragm).toBe("D1");
    expect(rows[2].values.diaphragm).toBe("D1");
    expect(rows[1].touched.has("diaphragm")).toBe(true);

    // Delete selected: removes added row outright and marks existing row deleted
    rows = toggleDeleteRows(rows, new Set(["3", rows[3].rowId]));
    expect(rows.length).toBe(3);
    expect(rows[2].deleted).toBe(true);
  });
});
