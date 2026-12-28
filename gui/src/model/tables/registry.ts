// Registry of editable model table definitions.

import { areaLoadsTableDef, areasTableDef } from "./areas";
import { areaSectionsTableDef } from "./areaSections";
import { framesTableDef } from "./frames";
import { frameSectionsTableDef } from "./frameSections";
import { jointsTableDef } from "./joints";
import { groupAssignmentsTableDef, groupsTableDef, pierLabelsTableDef, spandrelLabelsTableDef, wallLabelAssignmentsTableDef } from "./labelsAndGroups";
import { loadCasesTableDef } from "./loadCases";
import { loadCombinationsTableDef } from "./loadCombinations";
import { loadPatternsTableDef } from "./loadPatterns";
import { frameLoadsTableDef, jointLoadsTableDef } from "./loads";
import { materialsTableDef } from "./materials";
import { areaModifiersTableDef, frameModifiersTableDef } from "./modifiers";
import { restraintsTableDef, springsTableDef } from "./supports";
import type { TableDef } from "./types";

const DEFS: readonly TableDef[] = [
  materialsTableDef,
  frameSectionsTableDef,
  areaSectionsTableDef,
  loadPatternsTableDef,
  pierLabelsTableDef,
  spandrelLabelsTableDef,
  groupsTableDef,
  jointsTableDef,
  framesTableDef,
  areasTableDef,
  restraintsTableDef,
  springsTableDef,
  frameModifiersTableDef,
  areaModifiersTableDef,
  wallLabelAssignmentsTableDef,
  groupAssignmentsTableDef,
  jointLoadsTableDef,
  frameLoadsTableDef,
  areaLoadsTableDef,
  loadCasesTableDef,
  loadCombinationsTableDef,
];

const BY_ID = new Map<string, TableDef>(DEFS.map((d) => [d.id, d]));

export function getTableDef(id: string): TableDef | undefined {
  return BY_ID.get(id);
}

export function allTableDefs(): readonly TableDef[] {
  return DEFS;
}
