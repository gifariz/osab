// Localized tooltip reasons explaining why each read-only table cannot be edited in the grid (STEP 22).

import { t, type Key } from "../../i18n";
import { getTableDef } from "../../model/tables/registry";
import type { TableId } from "./tableData";

/** Window names (localized i18n keys) for model-definition tables edited in their own dialog. */
const OWN_WINDOW: Partial<Record<TableId, Key>> = {
  deckSections: "tbl.ro.win.deckSections",
  springProps: "tbl.ro.win.springProps",
  linkProps: "tbl.ro.win.linkProps",
  generatedHinges: "tbl.ro.win.generatedHinges",
  spectrumFunctions: "tbl.ro.win.spectrumFunctions",
  links: "tbl.ro.win.links",
  hingeAssignments: "tbl.ro.win.hingeAssignments",
  spectrumCases: "tbl.ro.win.spectrumCases",
  windLoads: "tbl.ro.win.windLoads",
};

/**
 * Returns the localized tooltip explaining why `id` is read-only, or null if `id` is editable.
 */
export function readOnlyReason(id: TableId): string | null {
  if (getTableDef(id)) return null;
  const winKey = OWN_WINDOW[id];
  if (winKey) return t("tbl.ro.ownWindow", { window: t(winKey) });
  return t("tbl.ro.analysis");
}
