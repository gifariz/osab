import { describe, expect, it } from "vitest";
import { changedOutside, diffTable, isEmptyChange } from "./diff";
import type { EditedRow, TableDef, TableRow } from "./types";

const SAMPLE_DEF: Pick<TableDef, "id" | "columns"> = {
  id: "widgets",
  columns: [
    { field: "name", label: "Name", kind: "text", required: true },
    { field: "kind", label: "Kind", kind: "words", choices: ["steel", "concrete"] },
    { field: "value", label: "Value", kind: "number", quantity: "modulus" },
    { field: "tag", label: "Tag", kind: "text", readOnly: true },
  ],
};

const MODEL_ROWS: TableRow[] = [
  { key: "W1", values: { name: "W1", kind: "steel", value: 200e6, tag: "auto-1" } },
  { key: "W2", values: { name: "W2", kind: "concrete", value: 30e6, tag: "auto-2" } },
];

describe("diffTable", () => {
  it("returns an empty change when nothing changed", () => {
    const edited: EditedRow[] = MODEL_ROWS.map((r) => ({ key: r.key, values: { ...r.values } }));
    const ch = diffTable(SAMPLE_DEF, MODEL_ROWS, edited);
    expect(isEmptyChange(ch)).toBe(true);
    expect(ch).toEqual({ table: "widgets", set: [], add: [], remove: [] });
  });

  it("emits only changed cells in set and omits untouched cells", () => {
    const edited: EditedRow[] = [
      { key: "W1", values: { name: "W1", kind: "steel", value: 210e6, tag: "ignored" } },
      { key: "W2", values: { name: "W2", kind: "concrete", value: 30e6, tag: "auto-2" } },
    ];
    const ch = diffTable(SAMPLE_DEF, MODEL_ROWS, edited);
    expect(ch).toEqual({
      table: "widgets",
      set: [{ key: "W1", values: { value: 210e6 } }],
      add: [],
      remove: [],
    });
  });

  it("treats a changed name on an existing key as a rename in set, never delete and add", () => {
    const edited: EditedRow[] = [
      { key: "W1", values: { name: "W1_RENAMED", kind: "steel", value: 200e6, tag: "auto-1" } },
      { key: "W2", values: { name: "W2", kind: "concrete", value: 30e6, tag: "auto-2" } },
    ];
    const ch = diffTable(SAMPLE_DEF, MODEL_ROWS, edited);
    expect(ch).toEqual({
      table: "widgets",
      set: [{ key: "W1", values: { name: "W1_RENAMED" } }],
      add: [],
      remove: [],
    });
  });

  it("respects the touched set so untouched numeric rounding differences are never emitted", () => {
    const edited: EditedRow[] = [
      {
        key: "W1",
        values: { name: "W1", kind: "steel", value: 200000000.0001, tag: "auto-1" },
        touched: new Set(["kind"]), // value was NOT touched
      },
      {
        key: "W2",
        values: { name: "W2", kind: "steel", value: 30000000.0001, tag: "auto-2" },
        touched: new Set(["kind"]),
      },
    ];
    const ch = diffTable(SAMPLE_DEF, MODEL_ROWS, edited);
    expect(ch).toEqual({
      table: "widgets",
      set: [{ key: "W2", values: { kind: "steel" } }],
      add: [],
      remove: [],
    });
  });

  it("handles additions and deletions (both omitted and marked deleted)", () => {
    const edited: EditedRow[] = [
      { key: "W1", values: { ...MODEL_ROWS[0].values }, deleted: true },
      { key: null, values: { name: "W3", kind: "steel", value: 195e6, tag: "ignore-ro" } },
    ];
    const ch = diffTable(SAMPLE_DEF, MODEL_ROWS, edited);
    expect(ch).toEqual({
      table: "widgets",
      set: [],
      add: [{ name: "W3", kind: "steel", value: 195e6 }],
      remove: ["W1", "W2"],
    });
  });
});

describe("changedOutside", () => {
  const change = { table: "widgets", set: [{ key: "W1", values: { value: 1 } }], add: [], remove: ["W2"] };

  it("is empty while the edited rows are as they were, also with rows added elsewhere", () => {
    const now = [...MODEL_ROWS.map((r) => ({ ...r, values: { ...r.values } })), { key: "W3", values: { name: "W3" } }];
    expect(changedOutside(SAMPLE_DEF, MODEL_ROWS, now, change)).toEqual([]);
  });

  it("names the rows changed, removed or taken by another row", () => {
    const now = [{ key: "W1", values: { ...MODEL_ROWS[0].values, kind: "concrete" } }];
    expect(changedOutside(SAMPLE_DEF, MODEL_ROWS, now, change)).toEqual(["W1", "W2"]);
  });
});
