import { describe, expect, it } from "vitest";
import { savedFile } from "../model/test/savedFile";
import { withEnglishEditError } from "./modelText";

import { addAreaAt } from "../model/areaOps";
import { assignLoadSet, deleteLoadSet, setLoadsOf, upsertLoadSet } from "../model/loadSets";
import { EditError, deleteLoadPattern, newModel, normalizeModel, upsertLoadPattern } from "../model/ops";

function floor() {
  let m = newModel({ xSpacings: [6, 6], ySpacings: [6], storyHeights: [4] });
  m = addAreaAt(m, [[0, 0, 4], [6, 0, 4], [6, 6, 4], [0, 6, 4]], "Slab1").model;
  m = addAreaAt(m, [[6, 0, 4], [12, 0, 4], [12, 6, 4], [6, 6, 4]], "Slab1").model;
  return m;
}

describe("shell load sets", () => {
  it("are assigned, read back from the file, and give their pressures by pattern", () => {
    let m = floor();
    const [live, dead] = ["Live", "Dead"];
    m = upsertLoadSet(m, null, { id: "OFFICE", loads: [{ pattern: dead, q: 1.5 }, { pattern: live, q: 2.4 }] });
    m = assignLoadSet(m, [m.areas[0].id], "OFFICE");
    expect(setLoadsOf(m, live)).toEqual([{ area: m.areas[0].id, set: "OFFICE", q: 2.4 }]);
    const again = normalizeModel(savedFile(m));
    expect(again.shell_load_sets).toEqual(m.shell_load_sets);
    expect(again.areas[0].load_set).toBe("OFFICE");
  });

  it("follow renames, and refuse deletes that would leave them dangling", () => {
    let m = floor();
    m = upsertLoadSet(m, null, { id: "OFFICE", loads: [{ pattern: "Live", q: 2.4 }] });
    m = assignLoadSet(m, [m.areas[0].id, m.areas[1].id], "OFFICE");
    m = upsertLoadSet(m, "OFFICE", { id: "OFFICE2", loads: [{ pattern: "Live", q: 3 }] });
    expect(m.areas.map((a) => a.load_set)).toEqual(["OFFICE2", "OFFICE2"]);
    m = upsertLoadPattern(m, "Live", { id: "LL", type: "live" });
    expect(m.shell_load_sets![0].loads[0].pattern).toBe("LL");
    expect(() => deleteLoadSet(m, "OFFICE2")).toThrow(EditError);
    expect(withEnglishEditError(() => deleteLoadPattern(m, "LL"))).toThrow(/load sets OFFICE2/);
    expect(() => upsertLoadSet(m, null, { id: "X", loads: [{ pattern: "LL", q: 1 }, { pattern: "LL", q: 2 }] })).toThrow(EditError);
    m = assignLoadSet(m, [m.areas[0].id, m.areas[1].id], null);
    expect(deleteLoadSet(m, "OFFICE2").shell_load_sets).toBeUndefined();
  });
});
