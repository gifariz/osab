// Time functions in the app: a record file read as the engine's loader reads it
// (the same cases as gui/src-tauri's `record_files_read_as_the_engine_reads_them`), and the named commands with the
// solver's checks, renames followed into motions and history loads, a deletion refused while in use.

import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { messageText } from "../i18n";
import { EditError, normalizeModel } from "../model/ops";
import { functionPoints, missingRecord, readNumbers, withRecord } from "../model/records";
import type { Model, TimeFunction } from "../model/types";

/** Record file texts and what they read as (skip, count, columns), shared with the desktop's Rust test. */
export const RECORD_CASES: { text: string; skip: number; count?: number; columns: "values" | "time-value"; numbers: number[] }[] = [
  { text: "HEADER\nNPTS= 4, DT= .01\n0.1 0.2\n-0.3,4e-2\n", skip: 2, columns: "values", numbers: [0.1, 0.2, -0.3, 0.04] },
  { text: "1\t2\t3\r\n4 5 6\r\n", skip: 0, count: 4, columns: "values", numbers: [1, 2, 3, 4] },
  { text: "t a\n0 0\n0.5 1\n0.5 .5\n1 0\n", skip: 1, columns: "time-value", numbers: [0, 0, 0.5, 1, 0.5, 0.5, 1, 0] },
  { text: "0 1 2 3 4 5\n", skip: 0, count: 2, columns: "time-value", numbers: [0, 1, 2, 3] },
];

const refused = (f: () => unknown, key: string) => {
  let e: unknown;
  try {
    f();
  } catch (x) {
    e = x;
  }
  expect(e, key).toBeInstanceOf(EditError);
  expect((e as EditError).key).toBe(key);
  expect(editErrorText(e as EditError, "en")).not.toMatch(/err\./);
  expect(editErrorText(e as EditError, "id")).not.toMatch(/err\./);
};

describe("a record file read as the loader reads it", () => {
  it("leaves the header lines out and reads every number in order", () => {
    for (const c of RECORD_CASES) expect(readNumbers(c.text, c.skip, c.count, c.columns), c.text).toEqual(c.numbers);
  });

  it("says why a file cannot be read", () => {
    const why = (text: string, columns: "values" | "time-value" = "values", skip = 0) => {
      const r = readNumbers(text, skip, undefined, columns);
      return Array.isArray(r) ? r : messageText(r.error, "en");
    };
    expect(why("1 2x 3")).toBe('line 1: "2x" is not a number (numbers that touch are not read)');
    expect(why("1 2\n3-4")).toBe('line 2: "3-4" is not a number (numbers that touch are not read)');
    expect(why("1 inf")).toBe('line 1: "inf" is not a finite number');
    expect(why("header only\n", "values", 1)).toBe("no numbers after the header lines");
    expect(why("0 1 2", "time-value")).toBe("an odd count of numbers for time-value pairs");
    const back = withRecord({ id: "F", file: "a.txt", columns: "time-value" }, "0 0\n1 1\n0.5 2\n");
    expect(messageText((back as { error: never }).error, "en")).toBe("its times go back");
  });

  it("puts the copy where the columns say, and gives the function's points", () => {
    const v = withRecord({ id: "F", file: "a.txt", columns: "values", dt: 0.5, values: [9] }, "1 2 3") as TimeFunction;
    expect(v.values).toEqual([1, 2, 3]);
    expect(functionPoints(v)).toEqual([[0, 1], [0.5, 2], [1, 3]]);
    const p = withRecord({ id: "F", file: "a.txt", columns: "time-value" }, "0 1\n2 3") as TimeFunction;
    expect(p.points).toEqual([[0, 1], [2, 3]]);
    expect("values" in p).toBe(false);
    expect(missingRecord({ id: "F", file: "a.txt", columns: "values", dt: 1 })).toBe(true);
    expect(missingRecord(v)).toBe(false);
  });
});

describe("the time function commands", () => {
  const base = (): Model =>
    normalizeModel({
      load_patterns: [{ id: "P" }],
      modal: { id: "Modal", modes: 2 },
      time_functions: [{ id: "H1", dt: 0.01, values: [0, 1] }, { id: "H2", points: [[0, 0], [1, 1]] }],
      ground_motions: [{ id: "GM", h1: "H1", h2: "H2" }],
      history_cases: [{ id: "TH", type: "modal", loads: [{ pattern: "P", function: "H2" }], steps: { count: 10, dt: 0.1 } }],
    });

  it("adds, edits and renames (followed into motions and history loads), and deletes what nothing uses", () => {
    let m = applyCommand(base(), "timeFunction.set", { oldId: null, fn: { id: "R", file: "records/R.txt", skip: 4, columns: "values", dt: 0.005, values: [0.1, 0.2] } });
    expect(m.time_functions![2]).toEqual({ id: "R", dt: 0.005, values: [0.1, 0.2], file: "records/R.txt", skip: 4, columns: "values" });
    m = applyCommand(m, "timeFunction.set", { oldId: "H2", fn: { id: "RAMP", points: [[0, 0], [10, 1]] } });
    expect(m.ground_motions![0].h2).toBe("RAMP");
    expect(m.history_cases![0].loads[0].function).toBe("RAMP");
    m = applyCommand(m, "timeFunction.delete", { id: "R" });
    expect(m.time_functions!.map((f) => f.id)).toEqual(["H1", "RAMP"]);
    refused(() => applyCommand(m, "timeFunction.delete", { id: "H1" }), "err.timeFunctionInUse");
  });

  it("refuses what the solver refuses", () => {
    const set = (fn: TimeFunction) => () => applyCommand(base(), "timeFunction.set", { oldId: null, fn });
    refused(set({ id: "H1", dt: 1, values: [0] }), "err.nameExists");
    refused(set({ id: "X" }), "err.tfOne");
    refused(set({ id: "X", dt: 1, values: [0], points: [[0, 0]] }), "err.tfOne");
    refused(set({ id: "X", values: [0] }), "err.tfDt");
    refused(set({ id: "X", dt: 0, values: [0] }), "err.tfDt");
    refused(set({ id: "X", dt: 1, points: [[0, 0]] }), "err.tfDtPoints");
    refused(set({ id: "X", points: [[1, 0], [0, 1]] }), "err.tfBack");
    refused(set({ id: "X", dt: 1, values: [NaN] }), "err.tfNumbers");
    refused(set({ id: "X", file: "C:/rec/a.txt", columns: "values", dt: 1 }), "err.tfPath");
    refused(set({ id: "X", file: "rec\\a.txt", columns: "values", dt: 1 }), "err.tfPath");
    refused(set({ id: "X", file: "a.txt", dt: 1 }), "err.tfColumns");
    refused(set({ id: "X", file: "a.txt", columns: "time-value", values: [1] }), "err.tfCopy");
    refused(set({ id: "X", dt: 1, values: [1], skip: 2 }), "err.tfFileFields");
    refused(set({ id: "X", file: "a.txt", columns: "values", dt: 1, count: 0 }), "err.tfCount");
  });
});
