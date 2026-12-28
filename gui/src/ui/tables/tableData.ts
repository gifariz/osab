// Display > Tables: what each table holds. Model tables come from the model; result tables from the
// chosen cases (a Case column first when a table has a set of rows per case).

import { messageText, t, type Key } from "../../i18n";
import { DECK_TYPES, PROPERTY_TYPE_KEYS, sectionWeight } from "../../model/deck";
import { effectiveAreaHinges, generatedNameFromReply, refusalFromReply, viewModelWithLibrary, type GeneratedHingesReply } from "../../model/hingeLibrary";
import { MATERIAL_TYPES, materialType } from "../../model/materials";
import { objectTypes, typeName } from "../../model/objectTypes";
import { endOffsets, offsetText } from "../../model/offsets";
import { modalResultsOf } from "../../model/caseSet";
import { springsOf } from "../../model/ops";
import { flagsFromFix } from "../../model/tables/supports";
import { sectionAreaModifiers } from "../../model/modifiers";
import { AREA_MODIFIERS, FRAME_MODIFIERS, LINK_DIRS, type AcceptanceResults, type Asce716, type CaseResult, type ComponentRatio, type DiaphragmMotion, type EnvelopeKind, type Group, type Id, type Material, type ModalResults, type Model, type ResultKind, type Results, type SpectrumFunction, type StepTable } from "../../model/types";
import { stageAbsentSets } from "../../model/stages";
import { cachedStepTable } from "../stepTables";
import { hasAcceptanceInputs } from "../../state/slices/results";
import { areaMeshText } from "../../model/storedMesh";
import { insertionText } from "../../model/insertion";
import { accStatusLabel, nothingText } from "../../scene/acceptanceWords";
import { resultLabel, stepCell } from "../../scene/buildResultsScene";
import { SHAPES, sectionShape } from "../../model/sectionShapes";
import type { UnitFormat } from "../../units/display";
import type { Quantity } from "../../units/units";

export type TableId =
  | "displacements"
  | "reactions"
  | "forces"
  | "linkForces"
  | "linkDeformations"
  | "componentStates"
  | "fiberWalls"
  | "acceptance"
  | "soilPressures"
  | "areaForces"
  | "joints"
  | "groups"
  | "groupAssignments"
  | "materials"
  | "frameSections"
  | "frames"
  | "restraints"
  | "springs"
  | "links"
  | "areas"
  | "areaSections"
  | "deckSections"
  | "springProps"
  | "linkProps"
  | "generatedHinges"
  | "hingeAssignments"
  | "jointLoads"
  | "frameLoads"
  | "areaLoads"
  | "loadPatterns"
  | "loadCases"
  | "loadCombinations"
  | "windLoads"
  | "frameModifiers"
  | "areaModifiers"
  | "meshJoints"
  | "meshElements"
  | "modalPeriods"
  | "modalRatios"
  | "modalLoadParticipation"
  | "bucklingFactors"
  | "centres"
  | "unstableJoints"
  | "spectrumFunctions"
  | "spectrumCases"
  | "baseReactions"
  | "storyDrifts"
  | "jointDrifts"
  | "storyForces"
  | "diaphragmCm"
  | "diaphragmAccelerations"
  | "modalDiaphragmCm"
  | "lateralLoads"
  | "windResponse"
  | "pierLabels"
  | "spandrelLabels"
  | "wallLabelAssignments"
  | "pierForces"
  | "spandrelForces"
  | "pierSections"
  | "spandrelSections"
  | "beamDesign";

/** A group of the tables tree: its label and its tables or sub-groups. */
export interface TableGroup {
  label: Key;
  items: (TableId | TableGroup)[];
}

/** The tables tree of Display > Tables. */
export const TABLE_TREE: TableGroup[] = [
  {
    label: "tbl.group.model",
    items: [
      { label: "tbl.group.properties", items: ["materials", "frameSections", "areaSections", "deckSections", "springProps", "linkProps", "generatedHinges", "frameModifiers", "areaModifiers", "spectrumFunctions", "pierLabels", "spandrelLabels"] },
      { label: "tbl.group.connectivity", items: ["joints", "frames", "areas", "links", "restraints", "springs", "groups", "groupAssignments", "hingeAssignments", "wallLabelAssignments"] },
      { label: "tbl.group.loads", items: ["loadPatterns", "loadCases", "loadCombinations", "spectrumCases", "jointLoads", "frameLoads", "areaLoads", "windLoads"] },
    ],
  },
  {
    label: "tbl.group.results",
    items: [
      { label: "tbl.group.joints", items: ["displacements", "reactions", "jointDrifts", "unstableJoints"] },
      { label: "tbl.group.elements", items: ["forces", "linkForces", "linkDeformations", "componentStates", "fiberWalls", "areaForces", "soilPressures", "beamDesign"] },
      { label: "tbl.group.structure", items: ["baseReactions", "storyDrifts", "storyForces", "lateralLoads", "windResponse", "centres", "diaphragmCm", "diaphragmAccelerations"] },
      { label: "tbl.group.walls", items: ["pierForces", "spandrelForces", "pierSections", "spandrelSections"] },
      { label: "tbl.group.modal", items: ["modalPeriods", "modalRatios", "modalLoadParticipation", "modalDiaphragmCm", "bucklingFactors"] },
      { label: "tbl.group.mesh", items: ["meshJoints", "meshElements"] },
      "acceptance",
    ],
  },
];

/** Each table's name. */
export const TABLE_LABEL: Record<TableId, Key> = {
  joints: "tbl.joints",
  frameSections: "tbl.frameSections",
  groups: "tbl.groups",
  groupAssignments: "tbl.groupAssignments",
  frames: "tbl.frames",
  restraints: "tbl.restraints",
  springs: "tbl.springs",
  links: "tbl.links",
  areas: "tbl.areas",
  materials: "tbl.materials",
  areaSections: "tbl.areaSections",
  deckSections: "tbl.deckSections",
  springProps: "tbl.springProps",
  linkProps: "tbl.linkProps",
  generatedHinges: "tbl.generatedHinges",
  hingeAssignments: "tbl.hingeAssignments",
  jointLoads: "tbl.jointLoads",
  frameLoads: "tbl.frameLoads",
  areaLoads: "tbl.areaLoads",
  loadPatterns: "tbl.loadPatterns",
  loadCases: "tbl.loadCases",
  loadCombinations: "tbl.loadCombinations",
  windLoads: "tbl.windLoads",
  frameModifiers: "tbl.frameModifiers",
  areaModifiers: "tbl.areaModifiers",
  spectrumFunctions: "tbl.spectrumFunctions",
  spectrumCases: "tbl.spectrumCases",
  displacements: "tbl.displacements",
  reactions: "tbl.reactions",
  forces: "tbl.forces",
  linkForces: "tbl.linkForces",
  linkDeformations: "tbl.linkDeformations",
  componentStates: "tbl.componentStates",
  fiberWalls: "tbl.fiberWalls",
  acceptance: "tbl.acceptance",
  soilPressures: "tbl.soilPressures",
  areaForces: "tbl.areaForces",
  baseReactions: "tbl.baseReactions",
  storyDrifts: "tbl.storyDrifts",
  jointDrifts: "tbl.jointDrifts",
  storyForces: "tbl.storyForces",
  diaphragmCm: "tbl.diaphragmCm",
  diaphragmAccelerations: "tbl.diaphragmAccelerations",
  modalDiaphragmCm: "tbl.modalDiaphragmCm",
  lateralLoads: "tbl.lateralLoads",
  windResponse: "tbl.windResponse",
  centres: "tbl.centres",
  unstableJoints: "tbl.unstableJoints",
  modalPeriods: "tbl.modalPeriods",
  modalRatios: "tbl.modalRatios",
  modalLoadParticipation: "tbl.modalLoadParticipation",
  bucklingFactors: "tbl.bucklingFactors",
  meshJoints: "tbl.meshJoints",
  meshElements: "tbl.meshElements",
  pierLabels: "tbl.pierLabels",
  spandrelLabels: "tbl.spandrelLabels",
  wallLabelAssignments: "tbl.wallLabelAssignments",
  pierForces: "tbl.pierForces",
  spandrelForces: "tbl.spandrelForces",
  pierSections: "tbl.pierSections",
  spandrelSections: "tbl.spandrelSections",
  beamDesign: "tbl.beamDesign",
};

/** Result tables with a set of rows per chosen case. */
export const CASE_TABLES: TableId[] = ["displacements", "reactions", "forces", "linkForces", "linkDeformations", "componentStates", "fiberWalls", "areaForces", "soilPressures", "baseReactions", "storyDrifts", "jointDrifts", "storyForces", "diaphragmCm", "diaphragmAccelerations", "lateralLoads", "windResponse", "pierForces", "spandrelForces"];

/** The kind of results each value table needs (fetched when the tables open); the others read the cases' summaries. */
export const TABLE_KINDS: Partial<Record<TableId, ResultKind>> = {
  displacements: "primary",
  reactions: "primary",
  forces: "frames",
  linkForces: "frames",
  linkDeformations: "primary",
  componentStates: "primary",
  fiberWalls: "primary",
  soilPressures: "primary",
  areaForces: "shells",
  jointDrifts: "stories",
  storyDrifts: "stories",
  storyForces: "stories",
  diaphragmCm: "stories",
  diaphragmAccelerations: "stories",
  pierForces: "piers",
  spandrelForces: "piers",
};
export const VALUE_TABLES = Object.keys(TABLE_KINDS) as TableId[];

/** Which direct-history `output.envelopes` kind supplies each result table (S5). */
export const TABLE_ENVELOPE_KIND: Partial<Record<TableId, EnvelopeKind>> = {
  displacements: "primary",
  reactions: "primary",
  baseReactions: "primary",
  linkForces: "primary",
  linkDeformations: "primary",
  soilPressures: "primary",
  fiberWalls: "primary",
  forces: "frames",
  areaForces: "shells",
  jointDrifts: "stories",
  storyDrifts: "stories",
  storyForces: "stories",
  diaphragmCm: "stories",
  diaphragmAccelerations: "stories",
  pierForces: "piers",
  spandrelForces: "piers",
  componentStates: "components",
};

/** Tables filtered by the chosen load patterns. */
export const PATTERN_TABLES: TableId[] = ["loadPatterns", "jointLoads", "frameLoads", "areaLoads", "windLoads"];

/** Whether the tree lists a table for this model and these results: it has something to show, or a first row can be
 * added to it (restraints, springs and joint loads need a joint, frame loads a frame, loads a load pattern). */
export function hasTable(id: TableId, m: Model, r: Results | null, hingeLibrary?: GeneratedHingesReply): boolean {
  const hasAreas = m.areas.length > 0 || m.area_sections.length > 0;
  const omittedKind = (kind: EnvelopeKind) => !!r?.cases.some((c) => c.envelopes !== undefined && !c.envelopes.includes(kind));
  switch (id) {
    case "spectrumFunctions":
      return !!m.spectrum_functions?.length;
    case "spectrumCases":
      return !!m.spectrum_cases?.length;
    case "windLoads":
      return m.load_patterns.some((p) => p.wind_loads?.length);
    case "jointLoads":
      return m.load_patterns.length > 0 && m.nodes.length > 0;
    case "frameLoads":
      return m.load_patterns.length > 0 && m.frames.length > 0;
    case "areas":
    case "areaSections":
    case "areaModifiers":
    case "areaLoads":
      return hasAreas;
    case "deckSections":
      return m.area_sections.some((s) => s.deck);
    case "restraints":
    case "springs":
      return m.nodes.length > 0;
    case "groups":
    case "groupAssignments":
      return !!m.groups?.length;
    case "springProps":
      return !!(m.line_spring_props?.length || m.area_spring_props?.length);
    case "links":
      return m.links.length > 0;
    case "linkProps":
      return !!m.link_properties?.length;
    case "generatedHinges":
      return (hingeLibrary?.generated.length ?? 0) > 0 || !!hingeLibrary?.loadError;
    case "hingeAssignments": {
      const lm = viewModelWithLibrary(m, hingeLibrary);
      return (
        lm.frames.some((f) => !!f.hinges?.length) ||
        lm.areas.some((a) => !!a.hinges?.length) ||
        lm.area_sections.some((s) => !!s.hinges?.length)
      );
    }
    case "displacements":
    case "reactions":
    case "forces":
    case "baseReactions":
      return !!r;
    case "linkForces":
      return !!r && (m.links.length > 0 || r.cases.some((c) => !!c.links?.length));
    case "linkDeformations": {
      // Links whose property has a law (a gap or hook).
      const laws = new Set((m.link_properties ?? []).filter((p) => p.nonlinear && Object.keys(p.nonlinear).length).map((p) => p.id));
      return !!r && m.links.some((l) => l.property !== undefined && laws.has(l.property));
    }
    case "componentStates": {
      const hasCompModel = (m.hinge_properties?.length ?? 0) > 0 || (m.link_properties ?? []).some((p) => p.nonlinear && Object.keys(p.nonlinear).length);
      return !!r && (!!r.has_components || r.cases.some((c) => !!c.components?.some((x) => !x.direction.startsWith("fiber."))) || (hasCompModel && omittedKind("components")));
    }
    case "fiberWalls": {
      const hasWalls =
        m.area_sections.some((s) => s.wall_reinforcement) ||
        m.areas.some((a) => a.wall_reinforcement) ||
        (m.hinge_properties ?? []).some((p) => p.type === "fiber-wall" || p.type === "fiber-frame") ||
        (m.hinge_rules ?? []).some((rule) => rule.type === "fiber-wall" || rule.type === "fiber-frame");
      return !!r && (!!r.has_fiber_walls || r.cases.some((c) => !!c.fiber_walls?.length) || (hasWalls && omittedKind("primary")));
    }
    case "acceptance":
      return !!r && hasAcceptanceInputs(m);
    case "soilPressures": {
      // Areas on a one-sided area spring.
      const oneSided = new Set((m.area_spring_props ?? []).filter((p) => p.one_sided && Object.keys(p.one_sided).length).map((p) => p.id));
      return !!r && m.areas.some((a) => a.area_spring !== undefined && oneSided.has(a.area_spring));
    }
    case "areaForces":
      return !!r && m.areas.length > 0;
    case "storyDrifts":
    case "jointDrifts":
    case "storyForces":
      return !!r && (!!r.has_stories || r.cases.some((c) => c.story_drifts?.length) || ((m.stories?.length ?? 0) > 0 && omittedKind("stories")));
    case "lateralLoads":
      return !!r?.cases.some((c) => c.lateral_loads?.length);
    case "windResponse":
      return !!r?.cases.some((c) => c.wind_response?.length);
    case "centres":
      return !!r?.diaphragm_centers?.length;
    case "diaphragmCm":
      return !!r?.has_stories && !!r.diaphragm_centers?.length;
    case "diaphragmAccelerations":
      return !!r?.has_stories && !!r.diaphragm_centers?.length && r.cases.some((c) => c.spectrum);
    case "modalDiaphragmCm":
      return modalResultsOf(r).some((mr) => mr.modes.some((m) => m.diaphragm_cm?.length));
    case "unstableJoints":
      return !!r?.instabilities?.length;
    case "pierLabels":
      return !!m.pier_labels?.length;
    case "spandrelLabels":
      return !!m.spandrel_labels?.length;
    case "wallLabelAssignments":
      return [...m.frames, ...m.areas].some((o) => o.pier || o.spandrel);
    case "pierForces":
      return !!r && (!!r.has_piers || r.cases.some((c) => c.pier_forces?.length) || (!!(m.pier_labels?.length || r.pier_sections?.length) && omittedKind("piers")));
    case "spandrelForces":
      return !!r && (!!r.has_spandrels || r.cases.some((c) => c.spandrel_forces?.length) || (!!(m.spandrel_labels?.length || r.spandrel_sections?.length) && omittedKind("piers")));
    case "pierSections":
      return !!r?.pier_sections?.length;
    case "spandrelSections":
      return !!r?.spandrel_sections?.length;
    case "beamDesign":
      return !!r?.beam_design?.length;
    case "modalPeriods":
    case "modalRatios":
      return !!r?.modal;
    case "modalLoadParticipation":
      return modalResultsOf(r).some((mr) => mr.load_participation?.length);
    case "bucklingFactors":
      return !!r?.buckling?.length;
    case "meshJoints":
    case "meshElements":
      return !!r?.mesh;
    default:
      return true;
  }
}

/** A table's columns (with their quantities: numbers in a column with one are shown in display units) and rows. */
export interface TableData {
  head: string[];
  qs: (Quantity | null)[];
  rows: (string | number)[][];
  /** Optional per-row warning highlight (e.g. acceptance usage ratio above 1). */
  warnRows?: boolean[];
  /** Optional error message when a table's backing query failed (e.g. generated hinges). */
  error?: string;
}

export interface TableContext {
  model: Model;
  results: Results | null;
  /** The chosen cases with their values (for the tables of `VALUE_TABLES`). */
  cases: CaseResult[];
  /** The chosen cases, values or not (their summaries: base reactions, story results). */
  heads: CaseResult[];
  /** The chosen load patterns (null: all). */
  patterns: Set<Id> | null;
  U: UnitFormat;
  /** Engine-evaluated acceptance results (for `acceptance` table). */
  acceptance?: AcceptanceResults | null;
  /** Backend-resolved generated hinges and refusals (for `generatedHinges` and `hingeAssignments` tables). */
  hingeLibrary?: GeneratedHingesReply;
  /** Step tables for staged cases (falls back to `cachedStepTable` when omitted). */
  stepTables?: Map<Id, StepTable>;
}

const isRotDir = (dir: string) => dir.startsWith("R") || dir === "M2" || dir === "M3" || dir === "T";

/** Display label of a component row's element: frame hinges use `frame (at)` via `mesh.hinge_links`, links use their id. */
export function componentElementLabel(element: Id, model: Model, results: Results | null): string {
  const ref = results?.mesh?.hinge_links?.[element];
  if (!ref) return element;
  const [frameId, hingeIdx] = ref;
  const frame = model.frames.find((f) => f.id === frameId);
  const hinge = frame?.hinges?.[hingeIdx];
  return hinge !== undefined ? `${frameId} (${hinge.at})` : `${frameId} (#${hingeIdx})`;
}

const accQtyLabel = (quantity: string, at?: string, force?: string): string => {
  if (quantity === "story_drift") return t(at === "end" ? "acc.qty.storyDriftEnd" : "acc.qty.storyDrift");
  if (quantity === "components") return t("acc.qty.components");
  if (quantity === "force") return force ? `${t("acc.qty.force")} (${force})` : t("acc.qty.force");
  if (quantity === "capacity") return t("acc.qty.capacity");
  if (quantity === "pier") return t("acc.qty.pier");
  if (quantity === "frame") return t("acc.qty.frame");
  if (quantity === "link") return t("acc.qty.link");
  if (quantity === "hinge") return t("acc.qty.hinge");
  if (quantity === "wall_fiber") return t("acc.qty.wallFiber");
  return quantity;
};

const accForceUnit = (force: string): Quantity => (isRotDir(force) ? "moment" : "force");

const accStatLabel = (stat: string): string => {
  if (stat === "mean") return t("acc.stat.mean");
  if (stat === "max") return t("acc.stat.max");
  return stat;
};

const accDemandUnit = (r: ComponentRatio): Quantity => {
  if (r.kind === "wall_fiber") return "strain";
  return isRotDir(r.direction) ? "rotation" : "displacement";
};

/** Builds the sub-tables of Acceptance Ratios (Summary, Checks, Story Drifts, Drift Profiles, Forces, Components, Status Bands, Records) from engine `AcceptanceResults`. */
export function buildAcceptanceTables(
  acc: AcceptanceResults,
  model: Model,
  U: UnitFormat,
): {
  carriedNote?: string;
  /** The checks that found nothing to check, by name with the reason. */
  nothingNote?: string;
  summaryChecks: TableData;
  checks: TableData;
  drifts: TableData;
  driftProfiles: TableData;
  forces: TableData;
  components: TableData;
  bands: TableData;
  records: TableData;
} {
  const hasCarried = (x?: { carried_substeps?: number }) => (x?.carried_substeps ?? 0) > 0;
  const fmtSci = (v?: number) => (v !== undefined && Number.isFinite(v) ? v.toExponential(3) : "");
  const carriedHead = [t("col.carried"), t("col.largestUnbalance"), t("col.energyError")];
  const carriedCells = (x?: { carried_substeps?: number; largest_unbalance?: number; energy_error?: number }): (string | number)[] =>
    hasCarried(x) ? [x!.carried_substeps!, fmtSci(x!.largest_unbalance), fmtSci(x!.energy_error)] : ["", "", ""];

  // A check that found nothing to check gives its reason in a column of its own, which other answers do not have.
  const isEmpty = (c: { status: string }) => c.status === "nothing_to_check";
  const checksHaveEmpty = (acc.checks ?? []).some(isEmpty);
  const checkHead = [
    t("col.id"),
    t("col.quantity"),
    t("col.over"),
    t("col.statistic"),
    t("col.limitState"),
    t("col.status"),
    t("col.largestRatio"),
    t("col.aboveOne"),
    t("col.unfinished"),
    ...(checksHaveEmpty ? [t("col.note")] : []),
  ];
  const checkRows: (string | number)[][] = [];
  const checkWarn: boolean[] = [];
  const formatUnfinished = (list?: { case: Id; step_reached?: number; time_reached?: number; message: string }[]) =>
    (list ?? [])
      .map((u) => {
        const at =
          u.time_reached !== undefined
            ? ` (${u.time_reached} s)`
            : u.step_reached !== undefined
              ? ` (${t("acc.stepN", { n: u.step_reached })})`
              : "";
        return `${u.case}: ${u.message}${at}`;
      })
      .join("; ");
  for (const ch of acc.checks ?? []) {
    const ok = ch.status === "ok";
    const ratio = ok && ch.largest_ratio !== undefined ? ch.largest_ratio : "";
    const unfinished = formatUnfinished(ch.unfinished);
    checkRows.push([
      ch.id,
      accQtyLabel(ch.quantity, ch.at, ch.force),
      ch.over,
      accStatLabel(ch.statistic),
      ch.limit_state ?? ch.force ?? "",
      accStatusLabel(ch.status),
      ratio,
      ch.above_one,
      unfinished,
      ...(checksHaveEmpty ? [nothingText(ch.why, ch.limit_state)] : []),
    ]);
    checkWarn.push(ok && ((ch.largest_ratio !== undefined && ch.largest_ratio > 1) || ch.above_one > 0));
  }

  const driftHasCarried = (acc.checks ?? []).some((ch) => (ch.drifts ?? []).some((d) => hasCarried(d)));
  const driftHead = [
    t("col.id"),
    t("col.story"),
    t("col.dir"),
    t("col.demand"),
    t("col.limit"),
    t("col.usageRatio"),
    t("col.governingCase"),
    t("col.stepOrTime"),
    ...(driftHasCarried ? carriedHead : []),
  ];
  const driftRows: (string | number)[][] = [];
  const driftWarn: boolean[] = [];
  for (const ch of acc.checks ?? []) {
    for (const d of ch.drifts ?? []) {
      const stepOrTime = d.governing_time !== undefined ? `${d.governing_time} s` : d.governing_step !== undefined ? String(d.governing_step) : "";
      driftRows.push([
        ch.id,
        d.story,
        d.dir,
        d.demand,
        d.limit,
        d.usage_ratio,
        d.governing_case,
        stepOrTime,
        ...(driftHasCarried ? carriedCells(d) : []),
      ]);
      driftWarn.push(d.exceeds || d.usage_ratio > 1);
    }
  }

  const allComps: { source: string; r: ComponentRatio }[] = [];
  for (const ch of acc.checks ?? []) {
    for (const r of ch.components ?? []) allComps.push({ source: ch.id, r });
  }
  const compHasCarried =
    allComps.some(({ r }) => hasCarried(r)) ||
    (acc.cases ?? []).some((ca) => hasCarried(ca) || (ca.components ?? []).some((r) => hasCarried(r)));
  const compRows: (string | number)[][] = [];
  const compWarn: boolean[] = [];

  const pushComp = (source: string, r: ComponentRatio) => {
    const q = accDemandUnit(r);
    const unit = q ? U.label(q) : "";
    const demand = q ? U.value(r.demand, q) : r.demand;
    const limit = q ? U.value(r.limit, q) : r.limit;
    const hingeText =
      r.kind === "hinge"
        ? r.at !== undefined
          ? `@ ${r.at}`
          : r.hinge !== undefined
            ? `#${r.hinge}`
            : ""
        : r.kind === "wall_fiber" && r.fiber !== undefined
          ? t("acc.fiberN", { n: r.fiber })
          : "";
    const stepOrTime = r.governing_time !== undefined ? `${r.governing_time} s` : r.governing_step !== undefined ? String(r.governing_step) : "";
    compRows.push([
      source,
      accQtyLabel(r.kind),
      r.element,
      hingeText,
      r.direction,
      r.sign,
      r.limit_state,
      demand,
      limit,
      unit,
      r.usage_ratio,
      r.governing_case,
      stepOrTime,
      "",
      ...(compHasCarried ? carriedCells(r) : []),
    ]);
    compWarn.push(r.exceeds || r.usage_ratio > 1);
  };

  for (const { source, r } of allComps) pushComp(source, r);
  for (const ca of acc.cases ?? []) {
    if (ca.status === "stopped") {
      const reached =
        ca.step_reached !== undefined && ca.time_reached !== undefined
          ? `${ca.step_reached} (${ca.time_reached} s)`
          : ca.time_reached !== undefined
            ? `${ca.time_reached} s`
            : ca.step_reached !== undefined
              ? String(ca.step_reached)
              : "";
      compRows.push([
        ca.case,
        accStatusLabel("stopped"),
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        "",
        ca.case,
        reached,
        ca.message ?? "",
        ...(compHasCarried ? carriedCells(ca) : []),
      ]);
      compWarn.push(false);
    } else {
      for (const r of ca.components ?? []) pushComp(ca.case, r);
    }
  }

  const compHead = [
    t("col.source"),
    t("col.kind"),
    t("col.element"),
    t("col.hinge"),
    t("col.dir"),
    t("col.sign"),
    t("col.limitState"),
    t("col.demand"),
    t("col.limit"),
    t("col.unit"),
    t("col.usageRatio"),
    t("col.governingCase"),
    t("col.stepOrTime"),
    t("col.note"),
    ...(compHasCarried ? carriedHead : []),
  ];

  // Status bands over record sets (A2).
  const firstLimit = model.limit_states?.[0]?.id;
  const belowLabel = firstLimit ? t("hinge.belowFirst", { first: firstLimit }) : t("acc.bandBelow");
  const statOrder: ("mean" | "max")[] = [];
  const recordIds: Id[] = [];
  for (const rs of acc.bands ?? []) {
    for (const cb of rs.components ?? []) {
      for (const sb of cb.set) {
        if (!statOrder.includes(sb.statistic)) statOrder.push(sb.statistic);
      }
      for (const rb of cb.records) {
        if (!recordIds.includes(rb.case)) recordIds.push(rb.case);
      }
    }
  }
  const orderedStats = (["mean", "max"] as const).filter((s) => statOrder.includes(s));
  const bandHead = [
    t("col.over"),
    t("col.kind"),
    t("col.element"),
    t("col.hinge"),
    t("col.dir"),
    t("col.sign"),
    ...orderedStats.flatMap((s) =>
      s === "mean" ? [t("col.bandMean"), t("col.governingMean")] : [t("col.bandMax"), t("col.governingMax")],
    ),
    ...recordIds,
    t("col.note"),
  ];
  const bandRows: (string | number)[][] = [];
  const bandWarn: boolean[] = [];
  const formatGov = (govCase: Id, step?: number, time?: number) => {
    const at = time !== undefined ? `${time} s` : step !== undefined ? t("acc.stepN", { n: step }) : "";
    return at ? `${govCase} (${at})` : govCase;
  };
  for (const rs of acc.bands ?? []) {
    if (rs.status !== "ok") {
      bandRows.push([
        rs.over,
        accStatusLabel(rs.status),
        "",
        "",
        "",
        "",
        ...orderedStats.flatMap(() => ["", ""]),
        ...recordIds.map(() => ""),
        rs.why ? nothingText(rs.why) : formatUnfinished(rs.unfinished),
      ]);
      bandWarn.push(false);
      continue;
    }
    for (const cb of rs.components ?? []) {
      const hingeText =
        cb.kind === "hinge"
          ? cb.at !== undefined
            ? `@ ${cb.at}`
            : cb.hinge !== undefined
              ? `#${cb.hinge}`
              : ""
          : "";
      const statCells = orderedStats.flatMap((s) => {
        const sb = cb.set.find((x) => x.statistic === s);
        return sb ? [sb.band ?? belowLabel, formatGov(sb.governing_case, sb.governing_step, sb.governing_time)] : ["", ""];
      });
      const recCells = recordIds.map((rid) => {
        const rb = cb.records.find((x) => x.case === rid);
        return rb ? (rb.band ?? belowLabel) : "";
      });
      bandRows.push([
        rs.over,
        accQtyLabel(cb.kind),
        cb.element,
        hingeText,
        cb.direction,
        cb.sign ?? "",
        ...statCells,
        ...recCells,
        "",
      ]);
      bandWarn.push(cb.set.some((sb) => sb.band !== null));
    }
  }

  // Force-controlled and capacity checks.
  const forceHasProperty = (acc.checks ?? []).some((ch) => (ch.forces ?? []).some((f) => f.property !== undefined));
  const forceHasCarried = (acc.checks ?? []).some((ch) => (ch.forces ?? []).some((f) => hasCarried(f)));
  const forceHead = [
    t("col.id"),
    t("col.kind"),
    t("col.element"),
    t("col.story"),
    t("col.location"),
    t("col.force"),
    ...(forceHasProperty ? [t("col.property")] : []),
    t("col.gravity"),
    t("col.demand"),
    t("col.capacity"),
    t("col.unit"),
    t("col.usageRatio"),
    t("col.governingCase"),
    t("col.stepOrTime"),
    ...(forceHasCarried ? carriedHead : []),
  ];
  const forceRows: (string | number)[][] = [];
  const forceWarn: boolean[] = [];
  for (const ch of acc.checks ?? []) {
    for (const f of ch.forces ?? []) {
      const q = accForceUnit(f.force);
      const loc =
        f.kind === "pier"
          ? f.at === "top"
            ? t("acc.force.top")
            : f.at === "bottom"
              ? t("acc.force.bottom")
              : ""
          : f.kind === "frame"
            ? f.station !== undefined && f.x !== undefined
              ? `#${f.station} (x = ${U.value(f.x, "distance")} ${U.label("distance")})`
              : f.station !== undefined
                ? `#${f.station}`
                : f.x !== undefined
                  ? `x = ${U.value(f.x, "distance")} ${U.label("distance")}`
                  : ""
            : "";
      const stepOrTime =
        f.governing_time !== undefined
          ? `${f.governing_time} s`
          : f.governing_step !== undefined
            ? String(f.governing_step)
            : "";
      forceRows.push([
        ch.id,
        accQtyLabel(f.kind),
        f.element,
        f.story ?? "",
        loc,
        f.force,
        ...(forceHasProperty ? [f.property ?? ""] : []),
        U.value(f.gravity, q),
        U.value(f.demand, q),
        U.value(f.capacity, q),
        U.label(q),
        f.usage_ratio,
        f.governing_case,
        stepOrTime,
        ...(forceHasCarried ? carriedCells(f) : []),
      ]);
      forceWarn.push(f.exceeds || f.usage_ratio > 1);
    }
  }

  // Acceptance summary (A4): checks overview, story drift profiles, and per-record completion.
  const summaryHasCarried = (acc.summary?.checks ?? []).some((cs) => hasCarried(cs.governing));
  const summaryHasEmpty = (acc.summary?.checks ?? []).some(isEmpty);
  const summaryHead = [
    t("col.id"),
    t("col.quantity"),
    t("col.over"),
    t("col.statistic"),
    t("col.limitState"),
    t("col.status"),
    t("col.total"),
    t("col.aboveOne"),
    t("col.largestRatio"),
    t("col.governingItem"),
    t("col.governingCase"),
    t("col.stepOrTime"),
    ...(summaryHasCarried ? carriedHead : []),
    ...(summaryHasEmpty ? [t("col.note")] : []),
  ];
  const summaryRows: (string | number)[][] = [];
  const summaryWarn: boolean[] = [];
  for (const cs of acc.summary?.checks ?? []) {
    const ok = cs.status === "ok";
    const gov = cs.governing;
    const stepOrTime =
      gov?.governing_time !== undefined
        ? `${gov.governing_time} s`
        : gov?.governing_step !== undefined
          ? String(gov.governing_step)
          : "";
    summaryRows.push([
      cs.id,
      accQtyLabel(cs.quantity, cs.at, cs.force),
      cs.over,
      accStatLabel(cs.statistic),
      cs.limit_state ?? cs.force ?? "",
      accStatusLabel(cs.status),
      cs.total,
      cs.above_one,
      ok && cs.largest_ratio !== undefined ? cs.largest_ratio : "",
      gov?.target ?? "",
      gov?.governing_case ?? "",
      stepOrTime,
      ...(summaryHasCarried ? carriedCells(gov) : []),
      ...(summaryHasEmpty ? [nothingText(cs.why, cs.limit_state)] : []),
    ]);
    summaryWarn.push(ok && ((cs.largest_ratio !== undefined && cs.largest_ratio > 1) || cs.above_one > 0));
  }

  const dpRecordIds: Id[] = [];
  for (const dp of acc.summary?.drift_profiles ?? []) {
    for (const st of dp.stories ?? []) {
      for (const r of st.records ?? []) {
        if (!dpRecordIds.includes(r.case)) dpRecordIds.push(r.case);
      }
    }
  }
  const dpHead = [
    t("col.id"),
    t("col.over"),
    t("col.statistic"),
    t("col.story"),
    t("col.dir"),
    t("col.demand"),
    t("col.limit"),
    t("col.usageRatio"),
    t("col.governingCase"),
    t("col.stepOrTime"),
    ...dpRecordIds,
  ];
  const dpRows: (string | number)[][] = [];
  const dpWarn: boolean[] = [];
  for (const dp of acc.summary?.drift_profiles ?? []) {
    for (const st of dp.stories ?? []) {
      const stepOrTime =
        st.governing_time !== undefined
          ? `${st.governing_time} s`
          : st.governing_step !== undefined
            ? String(st.governing_step)
            : "";
      const recCells = dpRecordIds.map((rid) => {
        const hit = st.records.find((r) => r.case === rid);
        return hit ? hit.demand : "";
      });
      dpRows.push([
        dp.check,
        dp.over,
        accStatLabel(dp.statistic),
        st.story,
        st.dir,
        st.demand,
        dp.limit,
        st.usage_ratio,
        st.governing_case,
        stepOrTime,
        ...recCells,
      ]);
      dpWarn.push(st.usage_ratio > 1);
    }
  }

  const recHasCarried = (acc.summary?.records ?? []).some((rec) => hasCarried(rec));
  const recHead = [
    t("col.case"),
    t("col.finished"),
    t("col.status"),
    t("col.stepReached"),
    t("col.timeReached"),
    ...(recHasCarried ? carriedHead : []),
    t("col.note"),
  ];
  const recRows: (string | number)[][] = [];
  const recWarn: boolean[] = [];
  for (const rec of acc.summary?.records ?? []) {
    recRows.push([
      rec.case,
      rec.finished ? t("acc.yes") : t("acc.no"),
      accStatusLabel(rec.status),
      rec.step_reached !== undefined ? rec.step_reached : "",
      rec.time_reached !== undefined ? `${rec.time_reached} s` : "",
      ...(recHasCarried ? carriedCells(rec) : []),
      rec.message ?? "",
    ]);
    recWarn.push(!rec.finished || hasCarried(rec));
  }

  // Collect unique carried-substep records across summary.records and cases for the top banner.
  const carriedMap = new Map<Id, { carried_substeps: number; largest_unbalance?: number; energy_error?: number }>();
  for (const rec of acc.summary?.records ?? []) {
    if (hasCarried(rec)) {
      carriedMap.set(rec.case, {
        carried_substeps: rec.carried_substeps!,
        largest_unbalance: rec.largest_unbalance,
        energy_error: rec.energy_error,
      });
    }
  }
  for (const ca of acc.cases ?? []) {
    if (hasCarried(ca) && !carriedMap.has(ca.case)) {
      carriedMap.set(ca.case, {
        carried_substeps: ca.carried_substeps!,
        largest_unbalance: ca.largest_unbalance,
        energy_error: ca.energy_error,
      });
    }
  }
  const carriedNote =
    carriedMap.size > 0
      ? t("acc.carriedBanner", {
          items: [...carriedMap.entries()]
            .map(([id, c]) =>
              t("acc.carriedItem", {
                case: id,
                n: c.carried_substeps,
                unbalance: fmtSci(c.largest_unbalance),
                energy: fmtSci(c.energy_error),
              }),
            )
            .join("; "),
        })
      : undefined;

  const emptyChecks = (acc.checks ?? []).filter(isEmpty);
  const nothingNote = emptyChecks.length
    ? t("acc.nothingBanner", { items: emptyChecks.map((ch) => t("acc.nothingItem", { id: ch.id, why: nothingText(ch.why, ch.limit_state) })).join("; ") })
    : undefined;

  return {
    carriedNote,
    nothingNote,
    summaryChecks: { head: summaryHead, qs: summaryHead.map(() => null), rows: summaryRows, warnRows: summaryWarn },
    checks: { head: checkHead, qs: checkHead.map(() => null), rows: checkRows, warnRows: checkWarn },
    drifts: { head: driftHead, qs: driftHead.map(() => null), rows: driftRows, warnRows: driftWarn },
    driftProfiles: { head: dpHead, qs: dpHead.map(() => null), rows: dpRows, warnRows: dpWarn },
    forces: { head: forceHead, qs: forceHead.map(() => null), rows: forceRows, warnRows: forceWarn },
    components: { head: compHead, qs: compHead.map(() => null), rows: compRows, warnRows: compWarn },
    bands: { head: bandHead, qs: bandHead.map(() => null), rows: bandRows, warnRows: bandWarn },
    records: { head: recHead, qs: recHead.map(() => null), rows: recRows, warnRows: recWarn },
  };
}

/** An ASCE 7-16 function's inputs in one cell. */
const asceText = (a: Asce716) => `Ss ${a.ss}, S1 ${a.s1}, TL ${a.tl}, ${a.site_class}${a.fa !== undefined ? `, Fa ${a.fa}` : ""}${a.fv !== undefined ? `, Fv ${a.fv}` : ""}`;
/** A code function's inputs in one cell (the names as the code writes them). */
const codeText = (f: SpectrumFunction) => {
  if (f.asce7_16) return asceText(f.asce7_16);
  const a = f.asce7_22;
  if (a)
    return [a.sds !== undefined ? `SDS ${a.sds}, SD1 ${a.sd1}` : `SMS ${a.sms}, SM1 ${a.sm1}`, `TL ${a.tl}`, a.site_class ?? ""].filter(Boolean).join(", ");
  const k = f.kds41_17_00 ?? {};
  const s = k.sds !== undefined ? `SDS ${k.sds}, SD1 ${k.sd1}` : [k.zone ? `${t("rs.zone")} ${k.zone}` : `S ${k.s}`, k.site ?? "", k.deep_stiff_site ? t("rs.deepStiff") : ""].filter(Boolean).join(", ");
  return `${s}, TL ${k.tl ?? 8}`;
};
const codeKind = (f: SpectrumFunction) => t(f.asce7_16 ? "rs.kind.asce" : f.asce7_22 ? "rs.kind.asce22" : "rs.kind.kds");

export function buildTable(id: TableId, ctx: TableContext): TableData {
  const { model, results, U } = ctx;
  let qs: (Quantity | null)[] = [];
  const col = (name: string, q: Quantity) => `${name} (${U.label(q)})`;
  const types = objectTypes(model);
  const mesh = results?.mesh;
  const patterns = model.load_patterns.filter((p) => !ctx.patterns || ctx.patterns.has(p.id));
  /** A Step column (Max, Min or the step of a multi-step case) when a chosen result has a step. */
  const steps = ctx.cases.some((c) => c.step !== undefined) || ctx.heads.some((c) => c.step !== undefined);
  const tableOf = (c: CaseResult) => ctx.stepTables?.get(c.id) ?? cachedStepTable(results, c.id);
  const absentOf = (c: CaseResult) => stageAbsentSets(model, results, c, tableOf(c));
  const shellParent = new Map((mesh?.shells ?? []).map((s) => [s.id, s.parent]));
  const areaOf = (el: Id) => shellParent.get(el) ?? el;
  const isAbsentComponent = (absent: ReturnType<typeof stageAbsentSets>, el: Id): boolean => {
    if (!absent) return false;
    const ref = results?.mesh?.hinge_links?.[el];
    if (ref) return absent.frames.has(ref[0]);
    return absent.links.has(el) || absent.areas.has(areaOf(el)) || absent.frames.has(el);
  };
  const caseCells = (c: CaseResult): (string | number)[] => (steps ? [c.id, stepCell(c, model, tableOf(c))] : [resultLabel(c, model, tableOf(c))]);
  /** Rows of every chosen case, each with the case (and step) first. */
  const perCase = (of: (c: CaseResult) => (string | number)[][], list = ctx.cases) => list.flatMap((c) => of(c).map((r) => [...caseCells(c), ...r]));
  /** The modal tables: rows of every modal case, with a Case column first when there is more than one. */
  const modalAll = modalResultsOf(results);
  const caseHead = modalAll.length > 1 ? [t("col.case")] : [];
  const perModal = (of: (mr: ModalResults) => (string | number)[][]) => modalAll.flatMap((mr) => of(mr).map((r) => (caseHead.length ? [mr.id, ...r] : r)));
  let head: string[] = [];
  let rows: (string | number)[][] = [];
  let warnRows: boolean[] | undefined;
  switch (id) {
    case "joints":
      head = [t("col.joint"), col("X", "distance"), col("Y", "distance"), col("Z", "distance"), t("col.diaphragm")];
      qs = [null, "distance", "distance", "distance"];
      rows = model.nodes.map((n) => [n.id, n.x, n.y, n.z, n.diaphragm ?? ""]);
      break;
    case "groups":
      head = [t("col.group"), t("col.color"), t("grp.count.nodes", { n: "" }).trim(), t("grp.count.frames", { n: "" }).trim(), t("grp.count.links", { n: "" }).trim(), t("grp.count.areas", { n: "" }).trim()];
      rows = (model.groups ?? []).map((g) => [g.id, g.color ?? "", g.nodes?.length ?? 0, g.frames?.length ?? 0, g.links?.length ?? 0, g.areas?.length ?? 0]);
      break;
    case "groupAssignments": {
      head = [t("col.group"), t("col.objectKind"), t("col.objects")];
      const kinds: [keyof Group, string][] = [
        ["nodes", t("col.joint")],
        ["frames", t("col.frame")],
        ["links", t("col.link")],
        ["areas", t("col.area")],
      ];
      rows = (model.groups ?? []).flatMap((g) => kinds.flatMap(([k, label]) => ((g[k] as string[] | undefined) ?? []).map((o) => [g.id, label, o])));
      break;
    }
    case "frameSections":
      head = [
        t("col.section"),
        t("col.shape"),
        col("A", "sectionArea"),
        col("I33", "length4"),
        col("I22", "length4"),
        col("I23", "length4"),
        col("J", "length4"),
        col("As2", "sectionArea"),
        col("As3", "sectionArea"),
        col(t("col.depth"), "sectionLength"),
        col(t("col.width"), "sectionLength"),
      ];
      qs = [null, null, "sectionArea", "length4", "length4", "length4", "length4", "sectionArea", "sectionArea", "sectionLength", "sectionLength"];
      rows = model.sections.map((s) => {
        // A nonprismatic section has no properties of its own (its segments' sections have them).
        if (s.nonprismatic) return [s.id, t("df.shapeNonprismatic"), "", "", "", "", "", "", "", "", ""];
        const shape = sectionShape(model, s);
        return [s.id, !shape ? t("df.shapeGeneral") : shape.type === "aisc" ? `AISC ${shape.name ?? ""}` : t(SHAPES[shape.type].label), s.A, s.I33, s.I22, s.I23 ?? 0, s.J, s.As2 ?? 0, s.As3 ?? 0, s.depth ?? "", s.width ?? ""];
      });
      break;
    case "frames":
      head = [t("col.frame"), t("col.objectType"), t("col.type"), t("col.jointI"), t("col.jointJ"), t("col.section"), t("col.material"), t("col.angle"), t("col.releases"), t("col.offsets", { unit: U.label("distance") }), t("col.insertion"), t("col.lineSpring")];
      const offsets = endOffsets(model);
      rows = model.frames.map((e) => [
        e.id,
        t(typeName(types.frames.get(e.id) ?? "brace", "frame")),
        e.type,
        e.nodes[0],
        e.nodes[1],
        e.section || t("obj.noSection"),
        e.material,
        e.angle ?? 0,
        (["i", "j"] as const).flatMap((end) => (e.releases?.[end]?.length ? [`${end}: ${e.releases[end]!.join(" ")}`] : [])).join(" · "),
        messageText(offsetText(e, offsets.get(e.id), (v) => U.value(v, "distance"))),
        messageText(insertionText(e.insertion, false)),
        e.line_spring ?? "",
      ]);
      break;
    case "restraints":
      head = [t("col.joint"), "UX", "UY", "UZ", "RX", "RY", "RZ"];
      rows = model.supports.map((s) => [s.node, ...flagsFromFix(s.fix).map((f) => (f ? "✓" : ""))]);
      break;
    case "springs":
      head = [t("col.joint"), ...["UX", "UY", "UZ"].map((d) => col(d, "transStiffness")), ...["RX", "RY", "RZ"].map((d) => col(d, "rotStiffness"))];
      qs = [null, "transStiffness", "transStiffness", "transStiffness", "rotStiffness", "rotStiffness", "rotStiffness"];
      rows = model.springs.map((s) => [s.node, ...springsOf(model, s.node)]);
      break;
    case "links":
      head = [t("col.link"), t("col.type"), t("col.jointI"), t("col.jointJ"), t("col.property"), t("col.angle")];
      rows = model.links.map((l) => [l.id, l.type, l.nodes[0], l.nodes[1], l.type === "linear" ? (l.property ?? "") : t("lk.rigid"), l.type === "linear" ? (l.angle ?? 0) : ""]);
      break;
    case "linkProps": {
      // Each direction: Fixed, Free or its spring's stiffness.
      const dirs = LINK_DIRS.map((d, k) => [d, k < 3 ? "transStiffness" : "rotStiffness"] as const);
      head = [t("col.property"), ...dirs.map(([d, q]) => col(d, q)), col(t("lk.dj2"), "distance"), col(t("lk.dj3"), "distance")];
      qs = [null, ...dirs.map(([, q]) => q), "distance", "distance"];
      rows = (model.link_properties ?? []).map((p) => [
        p.id,
        ...dirs.map(([d]) => (p.fixed?.includes(d) ? t("lk.fixed") : p.stiffness?.[d] !== undefined ? p.stiffness[d]! : t("lk.free"))),
        p.dj2 ?? 0,
        p.dj3 ?? 0,
      ]);
      break;
    }
    case "generatedHinges": {
      head = [
        t("col.generated"),
        t("col.rule"),
        t("col.type"),
        col(t("col.thickness").replace(/\s*\(\{unit\}\)/, ""), "sectionLength"),
        t("col.verticalRatio"),
        t("col.concrete"),
        t("col.steel"),
        t("col.objects"),
        t("col.sources"),
      ];
      qs = [null, null, null, "sectionLength"];
      rows = (ctx.hingeLibrary?.generated ?? []).map((g) => [
        g.name,
        g.rule,
        g.kind,
        g.definition.thickness ?? g.definition.length ?? "",
        g.definition.vertical ?? "",
        g.definition.concrete ?? g.definition.section?.rectangle?.concrete ?? "",
        g.definition.steel ?? g.definition.section?.rectangle?.steel ?? "",
        g.objects.join(", "),
        g.sources.map((s) => `${s.field} ← ${s.from}`).join("; "),
      ]);
      if (ctx.hingeLibrary?.loadError) {
        return { head, qs, rows, error: t("df.hlLoadError", { msg: ctx.hingeLibrary.loadError }) };
      }
      break;
    }
    case "hingeAssignments": {
      head = [
        t("col.objectKind"),
        t("col.id"),
        t("col.property"),
        t("col.generated"),
        t("col.at"),
        t("col.assignmentSource"),
      ];
      const warnFlags: boolean[] = [];
      const libModel = viewModelWithLibrary(model, ctx.hingeLibrary);
      const secMap = new Map(libModel.area_sections.map((s) => [s.id, s]));
      for (const f of libModel.frames) {
        for (const h of f.hinges ?? []) {
          const genName = generatedNameFromReply(ctx.hingeLibrary, f.id, h.property);
          const err = !genName ? refusalFromReply(ctx.hingeLibrary, h.property, f.id) : undefined;
          rows.push([
            t("col.frame"),
            f.id,
            h.property,
            genName ?? (err ? `${t("df.hlRefused")}: ${err}` : ""),
            h.at !== undefined ? h.at : "",
            t("col.frame"),
          ]);
          warnFlags.push(!!err);
        }
      }
      for (const a of libModel.areas) {
        const sec = secMap.get(a.section);
        const eff = effectiveAreaHinges(a, sec);
        const fromSection = !(a.hinges && a.hinges.length > 0);
        for (const h of eff) {
          const genName = generatedNameFromReply(ctx.hingeLibrary, a.id, h.property);
          const err = !genName ? refusalFromReply(ctx.hingeLibrary, h.property, a.id) : undefined;
          rows.push([
            t("col.area"),
            a.id,
            h.property,
            genName ?? (err ? `${t("df.hlRefused")}: ${err}` : ""),
            h.at ?? "",
            fromSection ? `${t("col.section")} ${a.section}` : t("col.area"),
          ]);
          warnFlags.push(!!err);
        }
      }
      if (warnFlags.some(Boolean)) warnRows = warnFlags;
      break;
    }
    case "areas":
      head = [t("col.area"), t("col.objectType"), t("col.corners"), t("col.section"), t("col.angle"), t("col.mesh"), t("col.diaphragm"), t("col.insertion"), t("col.areaSpring")];
      rows = model.areas.map((a) => [
        a.id,
        t(typeName(types.areas.get(a.id) ?? "wall", "area")),
        a.nodes.join(" "),
        a.section || t("obj.noSection"),
        a.angle ?? 0,
        messageText(areaMeshText(a)),
        a.diaphragm ?? "",
        a.opening ? "" : messageText(insertionText(a.insertion, true)),
        a.area_spring ?? "",
      ]);
      break;
    case "springProps": {
      head = [t("col.property"), t("col.type"), ...["U1", "U2", "U3"].map((d) => `${d} (${U.label("lineSpring")} | ${U.label("areaSpring")})`), col("R1", "lineRotSpring")];
      // Line and area values have different units: each row is shown in its own kind's unit.
      rows = [
        ...(model.line_spring_props ?? []).map((p) => [p.id, t("tbl.lineSpring"), ...[p.u1, p.u2, p.u3].map((v) => U.value(v ?? 0, "lineSpring")), U.value(p.r1 ?? 0, "lineRotSpring")]),
        ...(model.area_spring_props ?? []).map((p) => [p.id, t("tbl.areaSpring"), ...[p.u1, p.u2, p.u3].map((v) => U.value(v ?? 0, "areaSpring")), ""]),
      ];
      break;
    }
    case "areaSections":
      head = [t("col.section"), t("col.propertyType"), t("col.type"), t("col.material"), t("col.thickness", { unit: U.label("sectionLength") })];
      qs = [null, null, null, null, "sectionLength"];
      rows = model.area_sections.map((s) => [s.id, t(PROPERTY_TYPE_KEYS[s.property_type ?? "slab"]), s.type, s.material, s.thickness]);
      break;
    case "materials": {
      const st = (k: Key) => t(k, { unit: U.label("stress") });
      head = [t("col.material"), t("col.type"), t("col.E", { unit: U.label("modulus") }), t("col.nu"), t("col.G", { unit: U.label("modulus") }), t("col.unitWeight", { unit: U.label("weightPerVolume") }), st("col.fy"), st("col.fu"), st("col.fc")];
      qs = [null, null, "modulus", null, "modulus", "weightPerVolume", "stress", "stress", "stress"];
      const typeKey = (x: Material) => MATERIAL_TYPES.find(([k]) => k === materialType(x))?.[1] ?? "df.matOther";
      rows = model.materials.map((x) => [x.id, t(typeKey(x)), x.E, x.nu ?? "", x.G ?? "", x.weight ?? 0, x.fy ?? "", x.fu ?? "", x.fc ?? ""]);
      break;
    }
    case "deckSections": {
      const len = (k: Key) => t(k, { unit: U.label("sectionLength") });
      const fpa = (k: Key) => t(k, { unit: U.label("forcePerArea") });
      head = [t("col.section"), t("col.deckType"), t("col.material"), t("col.deckMaterial"), len("col.slabDepth"), len("col.ribDepth"), len("col.ribWidthTop"), len("col.ribWidthBottom"), len("col.ribSpacing"), len("col.shearThickness"), fpa("col.deckUnitWeight"), fpa("col.weightPerArea")];
      qs = [null, null, null, null, "sectionLength", "sectionLength", "sectionLength", "sectionLength", "sectionLength", "sectionLength", "forcePerArea", "forcePerArea"];
      rows = model.area_sections.flatMap((s) => {
        const d = s.deck;
        if (!d) return [];
        const typeKey = DECK_TYPES.find(([k]) => k === d.type)?.[1] ?? "df.deckFilled";
        return [[s.id, t(typeKey), s.material, d.steel, d.slab_depth, d.rib_depth, d.rib_width_top, d.rib_width_bottom, d.rib_spacing, d.shear_thickness, d.unit_weight, sectionWeight(model, s)]];
      });
      break;
    }
    case "frameModifiers": {
      head = [t("col.object"), ...FRAME_MODIFIERS];
      const row = (label: string, m?: Partial<Record<string, number>>) => (m && Object.keys(m).length ? [[label, ...FRAME_MODIFIERS.map((k) => m[k] ?? 1)]] : []);
      rows = [
        ...model.sections.flatMap((s) => row(t("mod.ofSection", { id: s.id }), s.modifiers)),
        ...model.frames.flatMap((e) => row(t("mod.ofFrame", { id: e.id }), e.modifiers)),
      ];
      break;
    }
    case "areaModifiers": {
      head = [t("col.object"), ...AREA_MODIFIERS];
      const row = (label: string, m?: Partial<Record<string, number>>) => (m && Object.keys(m).length ? [[label, ...AREA_MODIFIERS.map((k) => m[k] ?? 1)]] : []);
      rows = [
        ...model.area_sections.flatMap((s) => row(t("mod.ofAreaSection", { id: s.id }), sectionAreaModifiers(s))),
        ...model.areas.flatMap((a) => row(t("mod.ofArea", { id: a.id }), a.modifiers)),
      ];
      break;
    }
    case "jointLoads":
      head = [t("col.pattern"), t("col.joint"), ...["FX", "FY", "FZ"].map((d) => col(d, "force")), ...["MX", "MY", "MZ"].map((d) => col(d, "moment"))];
      qs = [null, null, "force", "force", "force", "moment", "moment", "moment"];
      rows = patterns.flatMap((lp) => lp.node_loads.map((l) => [lp.id, l.node, l.fx ?? 0, l.fy ?? 0, l.fz ?? 0, l.mx ?? 0, l.my ?? 0, l.mz ?? 0]));
      break;
    case "frameLoads":
      head = [t("col.pattern"), t("col.frame"), t("col.type"), t("col.dir"), col("w / w1", "forcePerLength"), col("w2", "forcePerLength"), col("P", "force"), t("col.from", { unit: U.label("distance") }), t("col.to", { unit: U.label("distance") })];
      qs = [null, null, null, null, "forcePerLength", "forcePerLength", "force", "distance", "distance"];
      rows = patterns.flatMap((lp) =>
        lp.frame_loads.map((l) => [
          lp.id,
          l.frame,
          l.type,
          l.dir,
          l.type === "uniform" ? l.w : l.type === "trapezoidal" ? l.w1 : "",
          l.type === "trapezoidal" ? l.w2 : "",
          l.type === "point" ? l.p : "",
          // Distances from end i, empty for the frame's own ends.
          l.type === "point" ? l.at : (l.from ?? ""),
          l.type === "point" ? "" : (l.to ?? ""),
        ]),
      );
      break;
    case "areaLoads":
      head = [t("col.pattern"), t("col.area"), t("col.dir"), col("q", "forcePerArea")];
      qs = [null, null, null, "forcePerArea"];
      rows = patterns.flatMap((lp) => lp.area_loads.map((l) => [lp.id, l.area, l.dir, l.q]));
      break;
    case "loadPatterns":
      head = [t("col.pattern"), t("col.type"), t("df.selfWeight"), t("col.loads")];
      rows = patterns.map((p) => [
        p.id,
        t(`lp.type.${p.type}` as Key),
        p.self_weight ?? 0,
        p.node_loads.length + p.frame_loads.length + p.area_loads.length + (p.wind_loads?.length ?? 0),
      ]);
      break;
    case "loadCases":
      head = [t("col.case"), t("col.pattern"), t("df.comboScale")];
      rows = model.load_cases.flatMap((c) => (c.loads.length ? c.loads.map((l) => [c.id, l.pattern, l.scale]) : [[c.id, "", ""]]));
      break;
    case "loadCombinations":
      head = [t("col.combo"), t("col.type"), t("col.part"), t("df.comboScale")];
      rows = model.load_combinations.flatMap((c) =>
        c.items.length ? c.items.map((it) => [c.id, c.type, it.case ?? it.combo ?? "", it.scale]) : [[c.id, c.type, "", 1]],
      );
      break;
    case "windLoads":
      head = [t("col.pattern"), t("lp.story"), t("lp.diaphragm"), col("Fx", "force"), col("Fy", "force"), col("Mz", "moment"), col("X", "distance"), col("Y", "distance")];
      qs = [null, null, null, "force", "force", "moment", "distance", "distance"];
      rows = patterns.flatMap((p) => (p.wind_loads ?? []).map((w) => [p.id, w.story, w.diaphragm, w.fx ?? 0, w.fy ?? 0, w.mz ?? 0, w.x, w.y]));
      break;
    case "areaForces":
      head = [
        t("col.area"),
        t("col.element"),
        t("col.joint"),
        ...["F11", "F22", "F12"].map((k) => col(k, "forcePerLength")),
        ...["M11", "M22", "M12"].map((k) => col(k, "momentPerLength")),
        ...["V13", "V23"].map((k) => col(k, "forcePerLength")),
      ];
      qs = [null, null, null, "forcePerLength", "forcePerLength", "forcePerLength", "momentPerLength", "momentPerLength", "momentPerLength", "forcePerLength", "forcePerLength"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.shells ?? [])
          .filter((s) => !absent?.areas.has(s.area))
          .flatMap((s) => s.corners.map((k) => [s.area, s.element, k.node, k.F11, k.F22, k.F12, k.M11, k.M22, k.M12, k.V13, k.V23]));
      });
      break;
    case "meshJoints":
      head = [t("col.joint"), col("X", "distance"), col("Y", "distance"), col("Z", "distance")];
      qs = [null, "distance", "distance", "distance"];
      rows = (mesh?.joints ?? []).map((j) => [j.id, j.x, j.y, j.z]);
      break;
    case "meshElements":
      head = [t("col.element"), t("col.parent"), t("col.corners")];
      rows = [...(mesh?.shells ?? []), ...(mesh?.frames ?? [])].map((el) => [el.id, el.parent, el.nodes.join(" ")]);
      break;
    case "displacements":
      head = [t("col.joint"), ...["UX", "UY", "UZ"].map((d) => col(d, "displacement")), ...["RX", "RY", "RZ"].map((d) => col(d, "rotation"))];
      qs = [null, "displacement", "displacement", "displacement", "rotation", "rotation", "rotation"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return c.displacements.filter((d) => !absent?.nodes.has(d.node)).map((d) => [d.node, d.ux, d.uy, d.uz, d.rx, d.ry, d.rz]);
      });
      break;
    case "reactions":
      head = [t("col.joint"), ...["FX", "FY", "FZ"].map((d) => col(d, "force")), ...["MX", "MY", "MZ"].map((d) => col(d, "moment"))];
      qs = [null, "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return c.reactions.filter((r) => !absent?.nodes.has(r.node)).map((r) => [r.node, r.fx, r.fy, r.fz, r.mx, r.my, r.mz]);
      });
      break;
    case "forces":
      head = [t("col.frame"), t("col.station", { unit: U.label("distance") }), ...["P", "V2", "V3"].map((d) => col(d, "force")), ...["T", "M2", "M3"].map((d) => col(d, "moment"))];
      qs = [null, "distance", "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return c.frames
          .filter((e) => !absent?.frames.has(e.element))
          .flatMap((e) => e.stations.map((s) => [e.element, s.x, s.P, s.V2, s.V3, s.T, s.M2, s.M3]));
      });
      break;
    case "unstableJoints":
      head = [t("col.joint"), t("col.dof"), t("col.digitsLost")];
      rows = (results?.instabilities ?? []).map((u) => [u.node, u.dof, u.digits_lost]);
      break;
    case "centres":
      head = [
        t("col.story"),
        t("lp.diaphragm"),
        col("MassX", "mass"),
        col("MassY", "mass"),
        col("XCM", "distance"),
        col("YCM", "distance"),
        col("CumMassX", "mass"),
        col("CumMassY", "mass"),
        col("XCCM", "distance"),
        col("YCCM", "distance"),
        col("XCR", "distance"),
        col("YCR", "distance"),
      ];
      qs = [null, null, "mass", "mass", "distance", "distance", "mass", "mass", "distance", "distance", "distance", "distance"];
      rows = (results?.diaphragm_centers ?? []).map((c) => [c.story, c.diaphragm, c.mass_x, c.mass_y, c.xcm ?? "", c.ycm ?? "", c.cum_mass_x, c.cum_mass_y, c.xccm ?? "", c.yccm ?? "", c.xcr ?? "", c.ycr ?? ""]);
      break;
    case "modalPeriods":
      head = [...caseHead, t("col.mode"), t("col.period"), t("col.frequency"), t("col.circular"), t("col.eigenvalue")];
      // A static mode of a Ritz case has no period.
      rows = perModal((mr) =>
        mr.modes.map((md) => (md.static_mode ? [md.mode, t("col.staticMode"), "", "", ""] : [md.mode, md.period, md.frequency, md.circular_frequency, md.eigenvalue])),
      );
      break;
    case "modalRatios":
      head = [...caseHead, t("col.mode"), t("col.period"), "UX", "UY", "UZ", t("col.sum", { d: "UX" }), t("col.sum", { d: "UY" }), t("col.sum", { d: "UZ" }), "RX", "RY", "RZ", t("col.sum", { d: "RX" }), t("col.sum", { d: "RY" }), t("col.sum", { d: "RZ" })];
      rows = perModal((mr) => mr.modes.map((md) => [md.mode, md.static_mode ? t("col.staticMode") : md.period, ...md.mass_ratio.slice(0, 3), ...md.sum_mass_ratio.slice(0, 3), ...md.mass_ratio.slice(3), ...md.sum_mass_ratio.slice(3)]));
      break;
    case "modalLoadParticipation":
      head = [...caseHead, t("col.type"), t("col.item"), t("col.staticPercent"), t("col.dynamicPercent")];
      rows = perModal((mr) => (mr.load_participation ?? []).map((l) => [l.kind === "acceleration" ? t("col.acceleration") : t("col.loadPattern"), l.name, l.static_percent, l.dynamic_percent]));
      break;
    case "bucklingFactors":
      head = [t("col.case"), t("col.mode"), t("col.bucklingFactor")];
      rows = (results?.buckling ?? []).flatMap((b) => b.modes.map((md) => [b.id, md.mode, md.factor]));
      break;
    case "spectrumFunctions":
      head = [t("col.function"), t("col.type"), t("rs.damping"), t("col.period"), t("col.value"), t("col.asce")];
      rows = (model.spectrum_functions ?? []).flatMap((f) =>
        f.asce7_16 || f.asce7_22 || f.kds41_17_00
          ? [[f.id, codeKind(f), f.damping ?? 0.05, "", "", codeText(f)]]
          : (f.points ?? []).map(([p, v], k) => [k ? "" : f.id, k ? "" : t("rs.kind.table"), k ? "" : (f.damping ?? 0.05), p, v, ""]),
      );
      break;
    case "spectrumCases":
      head = [t("col.case"), t("rs.dir"), t("rs.functionCol"), col(t("rs.scaleShort"), "acceleration"), t("rs.angle"), t("rs.damping"), t("rs.modalRule"), t("rs.dirRule"), t("rs.eccentricity")];
      qs = [null, null, null, "acceleration"];
      rows = (model.spectrum_cases ?? []).flatMap((c) =>
        c.loads.map((l, k) => [
          k ? "" : c.id,
          l.dir,
          l.function,
          l.scale,
          l.angle ?? 0,
          k ? "" : (c.damping ?? 0.05),
          k ? "" : t(`rs.rule.${c.modal_combination ?? "cqc"}` as Key),
          k ? "" : t(`rs.rule.${c.directional_combination ?? "srss"}` as Key) + (c.directional_combination === "absolute" ? ` (${c.abs_factor ?? 1})` : ""),
          k ? "" : (c.eccentricity ?? 0),
        ]),
      );
      break;
    case "baseReactions":
      head = [t("col.case"), ...(steps ? [t("col.step")] : []), ...["FX", "FY", "FZ"].map((d) => col(d, "force")), ...["MX", "MY", "MZ"].map((d) => col(d, "moment"))];
      qs = [null, ...(steps ? [null] : []), "force", "force", "force", "moment", "moment", "moment"];
      rows = ctx.heads.filter((rc) => rc.base_reaction).map((rc) => [...caseCells(rc), ...rc.base_reaction!]);
      break;
    case "storyDrifts":
      head = [t("col.story"), t("col.dir"), t("col.drift"), t("col.joint")];
      rows = perCase((c) => (c.story_drifts ?? []).map((d) => [d.story, d.dir, d.drift, d.node]));
      break;
    case "jointDrifts":
      head = [t("col.story"), t("col.joint"), t("col.jointBelow"), t("col.driftX"), t("col.driftY")];
      rows = perCase((c) => (c.joint_drifts ?? []).map((d) => [d.story, d.node, d.below, d.drift[0], d.drift[1]]));
      break;
    case "storyForces":
      head = [t("col.story"), t("col.location"), col("P", "force"), col("VX", "force"), col("VY", "force"), col("T", "moment"), col("MX", "moment"), col("MY", "moment")];
      qs = [null, null, "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase(
        (c) =>
          (c.story_forces ?? []).flatMap((f) => [
            [f.story, t("col.top"), ...f.top],
            [f.story, t("col.bottom"), ...f.bottom],
          ]),
      );
      break;
    case "diaphragmCm":
    case "modalDiaphragmCm": {
      // UX UY RZ at the centre of mass (rigid floors: the floor's motion there; semi-rigid ones: the motion of the
      // nearest joint of the diaphragm carried rigidly there), the centre, its masses and that joint.
      const cells = (d: DiaphragmMotion) => [d.story, d.diaphragm, ...d.u, d.joint, ...d.point, ...d.mass];
      head = [
        ...(id === "modalDiaphragmCm" ? [...caseHead, t("col.mode")] : []),
        t("col.story"),
        t("col.diaphragm"),
        col("UX", "displacement"),
        col("UY", "displacement"),
        col("RZ", "rotation"),
        t("col.joint"),
        col("X", "distance"),
        col("Y", "distance"),
        col("Z", "distance"),
        col("MassX", "mass"),
        col("MassY", "mass"),
        col("MMIRZ", "rotationalInertia"),
      ];
      qs = [...(id === "modalDiaphragmCm" ? [...caseHead.map(() => null), null] : []), null, null, "displacement", "displacement", "rotation", null, "distance", "distance", "distance", "mass", "mass", "rotationalInertia"];
      rows =
        id === "modalDiaphragmCm"
          ? perModal((mr) => mr.modes.flatMap((md) => (md.diaphragm_cm ?? []).map((d) => [md.mode, ...cells(d)])))
          : perCase((c) => (c.diaphragm_cm ?? []).map(cells));
      break;
    }
    case "diaphragmAccelerations":
      head = [t("col.story"), t("col.diaphragm"), ...["UX", "UY", "UZ"].map((d) => col(d, "acceleration")), "RX", "RY", "RZ"];
      qs = [null, null, "acceleration", "acceleration", "acceleration", null, null, null];
      rows = perCase((c) => (c.diaphragm_accelerations ?? []).map((a) => [a.story, a.diaphragm, ...a.max]));
      break;
    case "lateralLoads":
      // Part of each case's summary: shown without loading the case's values.
      head = [t("col.pattern"), t("col.story"), t("col.diaphragm"), col("FX", "force"), col("FY", "force"), col("MZ", "moment"), col("X", "distance"), col("Y", "distance")];
      qs = [null, null, null, "force", "force", "moment", "distance", "distance"];
      rows = perCase((c) => (c.lateral_loads ?? []).map((l) => [l.pattern, l.story, l.diaphragm ?? t("col.noDiaphragm"), l.fx, l.fy, l.mz, l.x, l.y]), ctx.heads);
      break;
    case "windResponse": {
      // Part of each case's summary, as the automatic lateral loads. Across-wind and torsional values only for a
      // high-rise building with those loads (blank otherwise).
      head = [
        t("col.pattern"),
        t("col.story"),
        col(t("col.alongDisp"), "displacement"),
        col(t("col.alongAccel"), "acceleration"),
        col(t("col.acrossDisp"), "displacement"),
        col(t("col.acrossAccel"), "acceleration"),
        col(t("col.rotation"), "rotation"),
        `${t("col.rotationAccel")} (rad/s²)`,
      ];
      qs = [null, null, "displacement", "acceleration", "displacement", "acceleration", "rotation", null];
      const or = (v: number | undefined) => v ?? "";
      rows = perCase((c) => (c.wind_response ?? []).map((w) => [w.pattern, w.story, w.along_disp, w.along_accel, or(w.across_disp), or(w.across_accel), or(w.rotation), or(w.rotation_accel)]), ctx.heads);
      break;
    }
    case "pierLabels":
      head = [t("col.label"), t("col.color")];
      rows = (model.pier_labels ?? []).map((l) => [l.id, l.color ?? ""]);
      break;
    case "spandrelLabels":
      head = [t("col.label"), t("col.multiStory"), t("col.color")];
      rows = (model.spandrel_labels ?? []).map((l) => [l.id, l.multi_story ? t("col.yes") : t("col.no"), l.color ?? ""]);
      break;
    case "wallLabelAssignments":
      head = [t("col.objectKind"), t("col.object"), t("col.pier"), t("col.spandrel")];
      rows = [
        ...model.frames.filter((f) => f.pier || f.spandrel).map((f) => [t("col.frame"), f.id, f.pier ?? "", f.spandrel ?? ""]),
        ...model.areas.filter((a) => a.pier || a.spandrel).map((a) => [t("col.area"), a.id, a.pier ?? "", a.spandrel ?? ""]),
      ];
      break;
    case "pierForces":
    case "spandrelForces": {
      const pier = id === "pierForces";
      head = [t("col.story"), t(pier ? "col.pier" : "col.spandrel"), t("col.location"), col("P", "force"), col("V2", "force"), col("V3", "force"), col("T", "moment"), col("M2", "moment"), col("M3", "moment")];
      qs = [null, null, null, "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase(
        (c) =>
          pier
            ? (c.pier_forces ?? []).flatMap((f) => [
                [f.story, f.pier, t("col.top"), ...f.top],
                [f.story, f.pier, t("col.bottom"), ...f.bottom],
              ])
            : (c.spandrel_forces ?? []).flatMap((f) => [
                [f.story, f.spandrel, t("col.left"), ...f.left],
                [f.story, f.spandrel, t("col.right"), ...f.right],
              ]),
      );
      break;
    }
    case "pierSections":
      head = [t("col.story"), t("col.pier"), t("col.axisAngle"), ...["X", "Y", "Z"].map((d) => col(t("col.cgBottom", { d }), "distance")), ...["X", "Y", "Z"].map((d) => col(t("col.cgTop", { d }), "distance"))];
      qs = [null, null, null, "distance", "distance", "distance", "distance", "distance", "distance"];
      rows = (results?.pier_sections ?? []).map((p) => [p.story, p.pier, p.angle, ...p.bottom, ...p.top]);
      break;
    case "spandrelSections":
      head = [t("col.story"), t("col.spandrel"), ...["X", "Y", "Z"].map((d) => col(t("col.cgLeft", { d }), "distance")), ...["X", "Y", "Z"].map((d) => col(t("col.cgRight", { d }), "distance"))];
      qs = [null, null, "distance", "distance", "distance", "distance", "distance", "distance"];
      rows = (results?.spandrel_sections ?? []).map((p) => [p.story, p.spandrel, ...p.left, ...p.right]);
      break;
    case "beamDesign": {
      // Each beam element's designed bars as the results give them; its frame (the element itself, or the frame it
      // is a piece of).
      const parent = new Map((mesh?.frames ?? []).map((p) => [p.id, p.parent]));
      head = [t("col.frame"), t("col.element"), col(t("col.top"), "sectionArea"), col(t("col.bottom"), "sectionArea"), t("col.cannotDesign")];
      qs = [null, null, "sectionArea", "sectionArea", null];
      rows = (results?.beam_design ?? []).map((b) => [parent.get(b.element) ?? b.element, b.element, b.top, b.bottom, b.failed ?? ""]);
      break;
    }
    case "linkForces":
      head = [t("col.link"), t("col.station", { unit: U.label("distance") }), ...["P", "V2", "V3"].map((d) => col(d, "force")), ...["T", "M2", "M3"].map((d) => col(d, "moment"))];
      qs = [null, "distance", "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.links ?? [])
          .filter((e) => !isAbsentComponent(absent, e.element))
          .flatMap((e) => e.stations.map((s) => [componentElementLabel(e.element, model, results), s.x, s.P, s.V2, s.V3, s.T, s.M2, s.M3]));
      });
      break;
    case "linkDeformations":
      head = [t("col.link"), ...["U1", "U2", "U3"].map((d) => col(d, "displacement")), ...["R1", "R2", "R3"].map((d) => col(d, "rotation"))];
      qs = [null, "displacement", "displacement", "displacement", "rotation", "rotation", "rotation"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.link_deformations ?? []).filter((d) => !absent?.links.has(d.element)).map((d) => [d.element, ...d.u]);
      });
      break;
    case "componentStates": {
      const items = ctx.cases.flatMap((c) => {
        const absent = absentOf(c);
        return (c.components ?? []).filter((x) => !x.direction.startsWith("fiber.") && !isAbsentComponent(absent, x.element));
      });
      const hasRot = items.some((x) => isRotDir(x.direction));
      const hasTrans = items.some((x) => !isRotDir(x.direction));
      const hasSteps = items.some((x) => x.steps !== undefined);
      const unitPair = (tq: Quantity, rq: Quantity) =>
        hasTrans && hasRot ? `${U.label(tq)} / ${U.label(rq)}` : hasRot ? U.label(rq) : U.label(tq);
      const forceTitle = hasRot && !hasTrans ? t("col.moment") : t("col.force");
      head = [
        t("col.element"),
        t("col.dir"),
        `${t("col.deformation")} (${unitPair("displacement", "rotation")})`,
        `${forceTitle} (${unitPair("force", "moment")})`,
        `${t("col.plastic")} (${unitPair("displacement", "rotation")})`,
        `${t("col.tangent")} (${unitPair("transStiffness", "rotStiffness")})`,
        t("col.branch"),
        ...(hasSteps ? [t("col.deformationStep"), t("col.forceStep"), t("col.plasticStep"), t("col.tangentStep")] : []),
      ];
      qs = head.map(() => null);
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.components ?? [])
          .filter((x) => !x.direction.startsWith("fiber.") && !isAbsentComponent(absent, x.element))
          .map((x) => {
            const rot = isRotDir(x.direction);
            const dq: Quantity = rot ? "rotation" : "displacement";
            const fq: Quantity = rot ? "moment" : "force";
            const kq: Quantity = rot ? "rotStiffness" : "transStiffness";
            return [
              componentElementLabel(x.element, model, results),
              x.direction,
              U.value(x.deformation, dq),
              U.value(x.force, fq),
              U.value(x.plastic, dq),
              U.value(x.tangent, kq),
              x.branch,
              ...(hasSteps ? (x.steps ? [...x.steps] : ["", "", "", ""]) : []),
            ];
          });
      });
      break;
    }
    case "fiberWalls": {
      const hasSteps = ctx.cases.some((c) => c.fiber_walls?.some((w) => w.steps !== undefined));
      head = [
        t("col.wall"),
        col(t("col.axial"), "force"),
        col(t("col.moment"), "moment"),
        t("col.concComp"),
        t("col.concTens"),
        t("col.steelComp"),
        t("col.steelTens"),
        ...(hasSteps
          ? [t("col.axialStep"), t("col.momentStep"), t("col.concCompStep"), t("col.concTensStep"), t("col.steelCompStep"), t("col.steelTensStep")]
          : []),
      ];
      qs = [null, "force", "moment", null, null, null, null, ...(hasSteps ? [null, null, null, null, null, null] : [])];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.fiber_walls ?? [])
          .filter((w) => !isAbsentComponent(absent, w.element))
          .map((w) => [
            componentElementLabel(w.element, model, results),
            w.axial,
            w.moment,
            w.concrete_compression,
            w.concrete_tension,
            w.steel_compression,
            w.steel_tension,
            ...(hasSteps ? (w.steps ? [...w.steps] : ["", "", "", "", "", ""]) : []),
          ]);
      });
      break;
    }
    case "acceptance": {
      const acc = ctx.acceptance ?? { checks: [], cases: [] };
      const built = buildAcceptanceTables(acc, model, U);
      return built.checks.rows.length ? built.checks : built.components;
    }
    case "soilPressures":
      head = [t("col.element"), t("col.joint"), col(t("col.pressure"), "forcePerArea")];
      qs = [null, null, "forcePerArea"];
      rows = perCase((c) => {
        const absent = absentOf(c);
        return (c.soil_pressures ?? []).filter((p) => !absent?.areas.has(areaOf(p.element))).map((p) => [p.element, p.node, p.pressure]);
      });
      break;
  }
  if (CASE_TABLES.includes(id) && id !== "baseReactions") {
    head = [t("col.case"), ...(steps ? [t("col.step")] : []), ...head];
    qs = [null, ...(steps ? [null] : []), ...qs];
  }
  return warnRows ? { head, qs, rows, warnRows } : { head, qs, rows };
}
