import { describe, expect, it } from "vitest";
import { setLang } from "../../i18n";
import { getTableDef } from "../../model/tables/registry";
import { readOnlyReason } from "./readOnlyReason";
import { TABLE_TREE, type TableGroup, type TableId } from "./tableData";

function allTreeIds(groups: readonly TableGroup[]): TableId[] {
  return groups.flatMap((g) => g.items.flatMap((it) => (typeof it === "string" ? [it] : allTreeIds([it]))));
}

describe("readOnlyReason", () => {
  it("explains every read-only table in both EN and ID, and returns null for editable tables", () => {
    const ids = allTreeIds(TABLE_TREE);
    expect(ids.length).toBeGreaterThan(30);

    for (const lang of ["en", "id"] as const) {
      setLang(lang);
      for (const id of ids) {
        const editable = Boolean(getTableDef(id));
        const reason = readOnlyReason(id);
        if (editable) {
          expect(reason).toBeNull();
        } else {
          expect(reason, `${lang} reason for ${id}`).toBeTruthy();
          expect(reason!.length).toBeGreaterThan(8);
        }
      }
    }
    setLang("en");
  });

  it("distinguishes analysis-output tables from tables edited in their own window", () => {
    setLang("en");
    expect(readOnlyReason("displacements")).toMatch(/analysis/i);
    expect(readOnlyReason("deckSections")).toMatch(/Define > Section Properties > Area Sections/);
    expect(readOnlyReason("windLoads")).toMatch(/Define > Load Patterns/);
    expect(readOnlyReason("joints")).toBeNull();
  });
});
