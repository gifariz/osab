// Named model commands: each edit is a name and plain data.
// A command's entry holds what it affects, a check of its arguments
// and the pure edit; `runCommand` is the one way the windows run it, through the store's edit (one undo entry,
// results kept or cleared by what it affects). The same name and arguments can later come from a script or an
// edited table. A command never reads the selection or other window state: the window passes the ids.

import { mergeFrames } from "../model/frameMerge";
import type { GeneratedHinge, MigratedWalls } from "../model/hingeLibrary";
import { assignArea } from "../model/areaOps";
import { pos } from "../model/geometry";
import { assignLoadSet } from "../model/loadSets";
import {
  EditError, assignFrame, copyDefinition, copyGeneratedHinge, deleteHingeProperty, deleteHingeRule, deleteMassSource, deleteModalCase, deleteMonitor, setMonitor, deleteTimeFunction, setTimeFunction, deleteHistoryCase, setHistoryCase, deleteBucklingCase, setBucklingCase, deleteGroundMotion, setGroundMotion, deleteRecordSet, setRecordSet, makeSetCombinations, applyMotionScales, importPierCapacityList, setAcceptance, setMassSource, setModalCase, setNamedMassSource, deleteCombination, deleteLinkProperty, deleteLoadCase, deleteLoadPattern, deleteObjects,
  moveNode, moveNodes, nonlinearCaseFromCombination, setAreaCracking, setAreaHinges, setCodeLoads, setDiaphragm, setFrameHinges, setInMesh, setLinkProperty,
  setLoadCase, setNotRun, setRestraints, setSpecial, setSprings, setWindLoads, upsertCombination, upsertHingeProperty, upsertHingeRule, upsertLinkProperty,
  upsertLoadPattern, type AcceptanceEdit, type CodeLoads, type DefinitionKind, type LoadCaseSpec, type OneSidedDof, type ParsedCapacityRow, type PatternSpec, type WindSettings,
} from "../model/ops";
import type { LoadMode } from "../model/ops/loads";
import { applyGridTable, withUnits, type GridTableEdit } from "../model/ops/settings";
import { applyStoryTable, type StoryEdit, type StoryRow } from "../model/stories";
import { removeStoredMeshes, storeMeshes } from "../model/storedMesh";
import { assignAreaSpring, assignLineSpring, deleteSpringProp, upsertSpringProp, type SpringKind } from "../model/springs";
import type { AreaHinge, Asce716Seismic, Asce716Wind, FrameHinge, HingeProperty, HingeRule, LinkProperty, LoadCombination, MassSource, ModalCase, Model, Monitor, TimeFunction, HistoryCase, BucklingCase, GroundMotion, RecordSet, OneSided, SeismicSpectrum, UserMesh, Vec3, WindLoad } from "../model/types";
import { assignWallLabel, type WallKind } from "../model/wallLabels";
import { messageText, t } from "../i18n";
import { applyTableChange, applyTableChanges, TableApplyError } from "../model/tables/apply";
import { setTableTranslator } from "../model/tables/helpers";

setTableTranslator(t, messageText);
import type { RowValues, TableChange } from "../model/tables/types";
import type { EditOptions } from "../state/slices/document";
import { useStore } from "../state/store";
import type { UnitSystem } from "../units/units";

type Affects = "analysis" | "display" | "acceptance";

interface Command<A, O> {
  affects: Affects;
  /** False: the edit clears the selection (objects deleted). */
  keepSelection: boolean;
  /** Edits that are not undo entries (display settings, the solver's orientation). */
  options?: EditOptions;
  /** The arguments as this command takes them; anything else is refused (`err.commandArgs`). */
  check(args: unknown): A;
  /** The edit: a new model and what the window needs back (a new name, the objects made), or an EditError. */
  apply(m: Model, args: A): { model: Model; out: O };
}

interface Extra {
  keepSelection?: boolean;
  options?: EditOptions;
}

/** A command whose edit gives only the new model. */
const command = <A>(affects: Affects, check: (args: unknown) => A, apply: (m: Model, args: A) => Model, extra: Extra = {}): Command<A, undefined> => ({
  affects,
  keepSelection: extra.keepSelection ?? true,
  options: extra.options,
  check,
  apply: (m, a) => ({ model: apply(m, a), out: undefined }),
});

/** A command whose edit also gives the window an output. */
const commandOut = <A, O>(affects: Affects, check: (args: unknown) => A, apply: (m: Model, args: A) => { model: Model; out: O }, extra: Extra = {}): Command<A, O> => ({
  affects,
  keepSelection: extra.keepSelection ?? true,
  options: extra.options,
  check,
  apply,
});

const noUndo: Extra = { options: { undo: false } };

// ---- Argument checks: plain data only ----

type Plain = Record<string, unknown>;

function bad(name: string): never {
  throw new EditError("err.commandArgs", { name });
}
const record = (name: string, v: unknown): Plain => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Plain) : bad(name));
const text = (name: string, v: unknown): string => (typeof v === "string" ? v : bad(name));
const textOrNull = (name: string, v: unknown): string | null => (v === null ? null : text(name, v));
const texts = (name: string, v: unknown): string[] => (Array.isArray(v) && v.every((x) => typeof x === "string") ? (v as string[]) : bad(name));
const textsOr = (name: string, v: unknown): string[] | undefined => (v === undefined ? undefined : texts(name, v));
const num = (name: string, v: unknown): number => (typeof v === "number" ? v : bad(name));
const numbers = (name: string, v: unknown): number[] => (Array.isArray(v) && v.every((x) => typeof x === "number") ? (v as number[]) : bad(name));
const flag = (name: string, v: unknown): boolean => (typeof v === "boolean" ? v : bad(name));
const flags = (name: string, v: unknown): boolean[] => (Array.isArray(v) && v.every((x) => typeof x === "boolean") ? (v as boolean[]) : bad(name));
const oneOf = <T extends string>(name: string, v: unknown, values: readonly T[]): T => (values.includes(v as T) ? (v as T) : bad(name));
const isPlain = (x: unknown): boolean =>
  x === null || ["string", "number", "boolean"].includes(typeof x) || (Array.isArray(x) ? x.every(isPlain) : typeof x === "object" && Object.getPrototypeOf(x) === Object.prototype && Object.values(x as Plain).every((y) => y === undefined || isPlain(y)));
/** An object of plain data (no functions, no class instances), kept as it is for the edit's own checks. */
function data<T>(name: string, v: unknown): T {
  return isPlain(v) && v !== null && typeof v === "object" ? (v as T) : bad(name);
}
/** A list of plain-data objects. */
const dataList = <T>(name: string, v: unknown): T[] => (Array.isArray(v) && v.every((x) => x !== null && typeof x === "object" && isPlain(x)) ? (v as T[]) : bad(name));
const sides = (name: string, v: unknown): Partial<Record<OneSidedDof, OneSided>> | undefined => (v === undefined ? undefined : data(name, v));
/** Number pairs (a Map's entries as plain data). */
const pairs = (name: string, v: unknown): [number, number][] =>
  Array.isArray(v) && v.every((p) => Array.isArray(p) && p.length === 2 && p.every((x) => typeof x === "number")) ? (v as [number, number][]) : bad(name);

/** The story and grid tables as plain data: the grid's glued line moves as [from, to] pairs. */
export interface StoryGridArgs {
  stories: StoryRow[] | null;
  grid: { next: GridTableEdit["next"]; glueX: [number, number][]; glueY: [number, number][] } | null;
}

/** A grid table edit as command arguments (its Maps as pairs). */
export const gridArgs = (g: GridTableEdit | null): StoryGridArgs["grid"] => (g ? { next: g.next, glueX: [...g.glueX], glueY: [...g.glueY] } : null);

// ---- The commands ----

export const COMMANDS = {
  // -- Load cases, link and spring properties (step 2e)

  /** Adds (`oldId` null) or edits a static load case: patterns, cracked settings, nonlinear static or stiffness from. */
  "loadCase.set": command(
    "analysis",
    (a) => {
      const r = record("loadCase.set", a);
      return { oldId: textOrNull("loadCase.set", r.oldId), loadCase: data<LoadCaseSpec>("loadCase.set", r.loadCase) };
    },
    (m, a) => setLoadCase(m, a.oldId, a.loadCase),
  ),
  "loadCase.delete": command(
    "analysis",
    (a) => ({ id: text("loadCase.delete", record("loadCase.delete", a).id) }),
    (m, a) => deleteLoadCase(m, a.id),
  ),
  /** A nonlinear static case (named `id`) applying combination `combo`'s factored load patterns. */
  "loadCase.fromCombination": command(
    "analysis",
    (a) => {
      const r = record("loadCase.fromCombination", a);
      return { combo: text("loadCase.fromCombination", r.combo), id: text("loadCase.fromCombination", r.id) };
    },
    (m, a) => nonlinearCaseFromCombination(m, a.combo, a.id),
  ),
  /** Adds (`oldId` null) or edits a link property, its gap and hook laws included. */
  "linkProperty.set": command(
    "analysis",
    (a) => {
      const r = record("linkProperty.set", a);
      return { oldId: textOrNull("linkProperty.set", r.oldId), property: data<LinkProperty>("linkProperty.set", r.property) };
    },
    (m, a) => upsertLinkProperty(m, a.oldId, a.property),
  ),
  "linkProperty.delete": command(
    "analysis",
    (a) => ({ id: text("linkProperty.delete", record("linkProperty.delete", a).id) }),
    (m, a) => deleteLinkProperty(m, a.id),
  ),
  /** Adds (`oldId` null) or edits a frame hinge property. */
  "hingeProperty.set": command(
    "analysis",
    (a) => {
      const r = record("hingeProperty.set", a);
      return {
        oldId: textOrNull("hingeProperty.set", r.oldId),
        property: data<HingeProperty>("hingeProperty.set", r.property),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("hingeProperty.set", r.migrated) }),
      };
    },
    (m, a) => upsertHingeProperty(m, a.oldId, a.property, a.migrated),
  ),
  "hingeProperty.delete": command(
    "analysis",
    (a) => ({ id: text("hingeProperty.delete", record("hingeProperty.delete", a).id) }),
    (m, a) => deleteHingeProperty(m, a.id),
  ),
  "hingeRule.set": command(
    "analysis",
    (a) => {
      const r = record("hingeRule.set", a);
      return {
        oldId: textOrNull("hingeRule.set", r.oldId),
        rule: data<HingeRule>("hingeRule.set", r.rule),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("hingeRule.set", r.migrated) }),
      };
    },
    (m, a) => upsertHingeRule(m, a.oldId, a.rule, a.migrated),
  ),
  "hingeRule.delete": command(
    "analysis",
    (a) => {
      const r = record("hingeRule.delete", a);
      return {
        id: text("hingeRule.delete", r.id),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("hingeRule.delete", r.migrated) }),
      };
    },
    (m, a) => deleteHingeRule(m, a.id, a.migrated),
  ),
  "hingeGenerated.copy": command(
    "analysis",
    (a) => {
      const r = record("hingeGenerated.copy", a);
      return {
        generated: data<GeneratedHinge>("hingeGenerated.copy", r.generated),
        newId: text("hingeGenerated.copy", r.newId),
        targetAreas: texts("hingeGenerated.copy", r.targetAreas),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("hingeGenerated.copy", r.migrated) }),
      };
    },
    (m, a) => copyGeneratedHinge(m, a.generated, a.newId, a.targetAreas, a.migrated),
  ),
  /** Assigns frame hinges to the named frames (skipping trusses and null frames). */
  "frameHinges.set": command(
    "analysis",
    (a) => {
      const r = record("frameHinges.set", a);
      return { frames: texts("frameHinges.set", r.frames), hinges: data<FrameHinge[]>("frameHinges.set", r.hinges) };
    },
    (m, a) => setFrameHinges(m, a.frames, a.hinges).model,
  ),
  /** Assigns hinge library entries (definitions or rules) to the named areas. */
  "areaHinges.set": command(
    "analysis",
    (a) => {
      const r = record("areaHinges.set", a);
      return {
        areas: texts("areaHinges.set", r.areas),
        hinges: data<AreaHinge[]>("areaHinges.set", r.hinges),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("areaHinges.set", r.migrated) }),
      };
    },
    (m, a) => setAreaHinges(m, a.areas, a.hinges, a.migrated),
  ),
  /** Imports a (pier, story, capacity) list into capacity-only V2 over-pier hinge entries and assigns them to walls. */
  "hinge.importCapacityList": command(
    "analysis",
    (a) => {
      const r = record("hinge.importCapacityList", a);
      return {
        rows: data<ParsedCapacityRow[]>("hinge.importCapacityList", r.rows),
        ...(r.migrated === undefined ? {} : { migrated: data<MigratedWalls>("hinge.importCapacityList", r.migrated) }),
      };
    },
    (m, a) => importPierCapacityList(m, a.rows, a.migrated).model,
  ),
  /** Adds (`oldId` null) or edits a line or area spring property, its one-sided directions included. */
  "springProperty.set": command(
    "analysis",
    (a) => {
      const r = record("springProperty.set", a);
      const kind = text("springProperty.set", r.kind);
      if (kind !== "line" && kind !== "area") bad("springProperty.set");
      return { kind: kind as SpringKind, oldId: textOrNull("springProperty.set", r.oldId), property: data<Plain>("springProperty.set", r.property) };
    },
    (m, a) => upsertSpringProp(m, a.kind, a.oldId, a.property as never),
  ),
  "springProperty.delete": command(
    "analysis",
    (a) => {
      const r = record("springProperty.delete", a);
      const kind = text("springProperty.delete", r.kind);
      if (kind !== "line" && kind !== "area") bad("springProperty.delete");
      return { kind: kind as SpringKind, id: text("springProperty.delete", r.id) };
    },
    (m, a) => deleteSpringProp(m, a.kind, a.id),
  ),
  /** Joint springs: the six stiffnesses added to, replacing or deleting the joints' springs; their one-sided directions. */
  "jointSprings.set": command(
    "analysis",
    (a) => {
      const r = record("jointSprings.set", a);
      const mode = text("jointSprings.set", r.mode);
      if (mode !== "add" && mode !== "replace" && mode !== "delete") bad("jointSprings.set");
      const values = numbers("jointSprings.set", r.values);
      if (values.length !== 6) bad("jointSprings.set");
      return { nodes: texts("jointSprings.set", r.nodes), values, mode: mode as LoadMode, sides: sides("jointSprings.set", r.sides) };
    },
    (m, a) => setSprings(m, a.nodes, a.values, a.mode, a.sides),
  ),

  // -- The case set: modal cases and mass sources

  /** Adds (`oldId` null) or edits a modal case: modes, Ritz starts, mass source, starting stiffness. */
  "modalCase.set": command(
    "analysis",
    (a) => {
      const r = record("modalCase.set", a);
      return { oldId: textOrNull("modalCase.set", r.oldId), modalCase: data<ModalCase>("modalCase.set", r.modalCase) };
    },
    (m, a) => setModalCase(m, a.oldId, a.modalCase),
  ),
  "modalCase.delete": command(
    "analysis",
    (a) => ({ id: text("modalCase.delete", record("modalCase.delete", a).id) }),
    (m, a) => deleteModalCase(m, a.id),
  ),
  /** Adds (`oldId` null) or edits a named mass source (Define > Mass Sources; the first is the default). */
  "massSource.set": command(
    "analysis",
    (a) => {
      const r = record("massSource.set", a);
      const source = data<MassSource & { id: string }>("massSource.set", r.source);
      text("massSource.set", source.id);
      return { oldId: textOrNull("massSource.set", r.oldId), source };
    },
    (m, a) => setNamedMassSource(m, a.oldId, a.source),
  ),
  "massSource.delete": command(
    "analysis",
    (a) => ({ id: text("massSource.delete", record("massSource.delete", a).id) }),
    (m, a) => deleteMassSource(m, a.id),
  ),
  /** The default mass source and the first modal case (null: none) in one edit (scripts; no menu item). */
  "massSource.setDefault": command(
    "analysis",
    (a) => {
      const r = record("massSource.setDefault", a);
      return { source: data<MassSource>("massSource.setDefault", r.source), modal: r.modal === null ? null : data<ModalCase>("massSource.setDefault", r.modal) };
    },
    (m, a) => setMassSource(m, a.source, a.modal),
  ),

  // -- Monitors (a case's histories follow them)

  /** Adds (`oldId` null) or edits a monitor: its name and one measure. */
  "monitor.set": command(
    "analysis",
    (a) => {
      const r = record("monitor.set", a);
      const monitor = data<Monitor>("monitor.set", r.monitor);
      text("monitor.set", monitor.id);
      return { oldId: textOrNull("monitor.set", r.oldId), monitor };
    },
    (m, a) => setMonitor(m, a.oldId, a.monitor),
  ),
  "monitor.delete": command(
    "analysis",
    (a) => ({ id: text("monitor.delete", record("monitor.delete", a).id) }),
    (m, a) => deleteMonitor(m, a.id),
  ),

  // -- Time functions

  /** Adds (`oldId` null) or edits a time function: values, points or a record file with its copy. */
  "timeFunction.set": command(
    "analysis",
    (a) => {
      const r = record("timeFunction.set", a);
      const fn = data<TimeFunction>("timeFunction.set", r.fn);
      text("timeFunction.set", fn.id);
      return { oldId: textOrNull("timeFunction.set", r.oldId), fn };
    },
    (m, a) => setTimeFunction(m, a.oldId, a.fn),
  ),
  "timeFunction.delete": command(
    "analysis",
    (a) => ({ id: text("timeFunction.delete", record("timeFunction.delete", a).id) }),
    (m, a) => deleteTimeFunction(m, a.id),
  ),

  /** Adds (`oldId` null) or edits a history case: its modal case, loads, output grid, start, damping and snapshots. */
  "historyCase.set": command(
    "analysis",
    (a) => {
      const r = record("historyCase.set", a);
      const historyCase = data<HistoryCase>("historyCase.set", r.historyCase);
      text("historyCase.set", historyCase.id);
      return { oldId: textOrNull("historyCase.set", r.oldId), historyCase };
    },
    (m, a) => setHistoryCase(m, a.oldId, a.historyCase),
  ),
  "historyCase.delete": command(
    "analysis",
    (a) => ({ id: text("historyCase.delete", record("historyCase.delete", a).id) }),
    (m, a) => deleteHistoryCase(m, a.id),
  ),
  /** Adds (`oldId` null) or edits a buckling case: its loads, modes and start stiffness. */
  "bucklingCase.set": command(
    "analysis",
    (a) => {
      const r = record("bucklingCase.set", a);
      const bucklingCase = data<BucklingCase>("bucklingCase.set", r.bucklingCase);
      text("bucklingCase.set", bucklingCase.id);
      return { oldId: textOrNull("bucklingCase.set", r.oldId), bucklingCase };
    },
    (m, a) => setBucklingCase(m, a.oldId, a.bucklingCase),
  ),
  "bucklingCase.delete": command(
    "analysis",
    (a) => ({ id: text("bucklingCase.delete", record("bucklingCase.delete", a).id) }),
    (m, a) => deleteBucklingCase(m, a.id),
  ),

  /** Adds (`oldId` null) or edits a ground motion: its one or two functions, unit and factor. */
  "groundMotion.set": command(
    "analysis",
    (a) => {
      const r = record("groundMotion.set", a);
      const motion = data<GroundMotion>("groundMotion.set", r.motion);
      text("groundMotion.set", motion.id);
      return { oldId: textOrNull("groundMotion.set", r.oldId), motion };
    },
    (m, a) => setGroundMotion(m, a.oldId, a.motion),
  ),
  "groundMotion.delete": command(
    "analysis",
    (a) => ({ id: text("groundMotion.delete", record("groundMotion.delete", a).id) }),
    (m, a) => deleteGroundMotion(m, a.id),
  ),
  /** Adds (`oldId` null) or edits a record set: its motions, target, spectrum rule, damping, periods and ratio. */
  "recordSet.set": command(
    "analysis",
    (a) => {
      const r = record("recordSet.set", a);
      const set = data<RecordSet>("recordSet.set", r.set);
      text("recordSet.set", set.id);
      return { oldId: textOrNull("recordSet.set", r.oldId), set };
    },
    (m, a) => setRecordSet(m, a.oldId, a.set),
  ),
  "recordSet.delete": command(
    "analysis",
    (a) => ({ id: text("recordSet.delete", record("recordSet.delete", a).id) }),
    (m, a) => deleteRecordSet(m, a.id),
  ),
  /** A record set's combinations made for the user: per record gravity plus the record, then their mean with its rule. */
  "recordSet.makeCombinations": command(
    "analysis",
    (a) => {
      const r = record("recordSet.makeCombinations", a);
      return {
        set: text("recordSet.makeCombinations", r.set),
        gravity: textOrNull("recordSet.makeCombinations", r.gravity),
        cases: texts("recordSet.makeCombinations", r.cases),
        mean: text("recordSet.makeCombinations", r.mean),
        of: oneOf("recordSet.makeCombinations", r.of, ["peaks", "extremes"] as const),
      };
    },
    (m, a) => makeSetCombinations(m, a),
  ),

  /** Replaces `limit_states` and `acceptance.checks` atomically (changes no analysis result, so results stay). */
  "acceptance.set": command(
    "acceptance",
    (a): AcceptanceEdit => {
      const r = record("acceptance.set", a);
      const limit_states = Array.isArray(r.limit_states) ? (r.limit_states as AcceptanceEdit["limit_states"]) : bad("acceptance.set");
      const checks = Array.isArray(r.checks) ? (r.checks as AcceptanceEdit["checks"]) : bad("acceptance.set");
      const renames = r.renames === undefined ? undefined : (record("acceptance.set", r.renames) as Record<string, string>);
      return { limit_states, checks, ...(renames ? { renames } : {}) };
    },
    (m, a) => setAcceptance(m, a),
  ),

  /** The scaling tool's factors written into the motions: [motion, factor] pairs. */
  "groundMotion.scales": command(
    "analysis",
    (a) => {
      const r = record("groundMotion.scales", a);
      const factors = Array.isArray(r.factors) && r.factors.every((p) => Array.isArray(p) && p.length === 2 && typeof p[0] === "string" && typeof p[1] === "number") ? (r.factors as [string, number][]) : bad("groundMotion.scales");
      return { factors };
    },
    (m, a) => applyMotionScales(m, a.factors),
  ),

  // -- Load patterns, combinations and copies of definitions

  /** Adds (`oldId` null) or edits a load pattern: name, type, self weight multiplier. */
  "loadPattern.set": command(
    "analysis",
    (a) => {
      const r = record("loadPattern.set", a);
      return { oldId: textOrNull("loadPattern.set", r.oldId), pattern: data<PatternSpec>("loadPattern.set", r.pattern) };
    },
    (m, a) => upsertLoadPattern(m, a.oldId, a.pattern),
  ),
  "loadPattern.delete": command(
    "analysis",
    (a) => ({ id: text("loadPattern.delete", record("loadPattern.delete", a).id) }),
    (m, a) => deleteLoadPattern(m, a.id),
  ),
  /** A wind or seismic pattern's user load rows (per story and diaphragm) and where they act. */
  "loadPattern.windLoads": command(
    "analysis",
    (a) => {
      const r = record("loadPattern.windLoads", a);
      return {
        pattern: text("loadPattern.windLoads", r.pattern),
        rows: dataList<WindLoad>("loadPattern.windLoads", r.rows),
        settings: data<WindSettings>("loadPattern.windLoads", r.settings),
      };
    },
    (m, a) => setWindLoads(m, a.pattern, a.rows, a.settings),
  ),
  /** A pattern's loads from a code (`kind`, its settings in `spec`); `spec` null removes them. */
  "loadPattern.codeLoads": command(
    "analysis",
    (a) => {
      const r = record("loadPattern.codeLoads", a);
      return {
        pattern: text("loadPattern.codeLoads", r.pattern),
        kind: oneOf<CodeLoads>("loadPattern.codeLoads", r.kind, ["asce7-16", "asce7-22", "kds41-17-00", "kds41-12-00"]),
        spec: r.spec === null ? null : data<Asce716Seismic | SeismicSpectrum | Asce716Wind>("loadPattern.codeLoads", r.spec),
      };
    },
    (m, a) => setCodeLoads(m, a.pattern, a.kind, a.spec),
  ),
  /** Adds (`oldId` null) or edits a load combination. */
  "combination.set": command(
    "analysis",
    (a) => {
      const r = record("combination.set", a);
      return { oldId: textOrNull("combination.set", r.oldId), combination: data<LoadCombination>("combination.set", r.combination) };
    },
    (m, a) => upsertCombination(m, a.oldId, a.combination),
  ),
  "combination.delete": command(
    "analysis",
    (a) => ({ id: text("combination.delete", record("combination.delete", a).id) }),
    (m, a) => deleteCombination(m, a.id),
  ),
  /** A copy of a definition, listed after it under a new name; out: the new name. */
  "definition.copy": commandOut(
    "analysis",
    (a) => {
      const r = record("definition.copy", a);
      return {
        kind: oneOf<DefinitionKind>("definition.copy", r.kind, ["material", "section", "areaSection", "pattern", "case", "combo"]),
        id: text("definition.copy", r.id),
      };
    },
    (m, a) => {
      const r = copyDefinition(m, a.kind, a.id);
      return { model: r.model, out: r.id };
    },
  ),

  // -- Objects

  /** Deletes these objects (and what hangs on them); the selection is cleared. */
  "objects.delete": command(
    "analysis",
    (a) => {
      const r = record("objects.delete", a);
      const ids = (k: string) => texts("objects.delete", r[k]);
      return { nodes: ids("nodes"), frames: ids("frames"), links: ids("links"), areas: ids("areas") };
    },
    (m, a) => deleteObjects(m, a.nodes, a.frames, a.links, a.areas),
    { keepSelection: false },
  ),
  /** Edit > Merge Frames on these frames; out: the frames made and those left as they were, and how many merged. */
  "frames.merge": commandOut(
    "analysis",
    (a) => ({ frames: texts("frames.merge", record("frames.merge", a).frames) }),
    (m, a) => {
      const r = mergeFrames(m, a.frames);
      return { model: r.model, out: { ids: r.ids, merged: r.merged } };
    },
  ),
  /** Edit > Remove Stored Mesh: these areas are auto-meshed again. */
  "areas.removeStoredMeshes": command(
    "analysis",
    (a) => ({ areas: texts("areas.removeStoredMeshes", record("areas.removeStoredMeshes", a).areas) }),
    (m, a) => removeStoredMeshes(m, a.areas),
  ),
  /** Edit > Store Mesh: each area's mesh as given. */
  "areas.storeMeshes": command(
    "analysis",
    (a) => {
      const list = dataList<{ area: unknown; mesh: unknown }>("areas.storeMeshes", record("areas.storeMeshes", a).meshes);
      return { meshes: list.map((x) => ({ area: text("areas.storeMeshes", x.area), mesh: data<UserMesh>("areas.storeMeshes", x.mesh) })) };
    },
    (m, a) => storeMeshes(m, new Map(a.meshes.map((x) => [x.area, x.mesh]))),
  ),
  /** Moves a joint to a point. */
  "joint.move": command(
    "analysis",
    (a) => {
      const r = record("joint.move", a);
      const p = numbers("joint.move", r.position);
      if (p.length !== 3) bad("joint.move");
      return { id: text("joint.move", r.id), position: p as Vec3 };
    },
    (m, a) => moveNode(m, a.id, a.position),
  ),
  /** The model as the solver re-oriented it after a joint move (member end order): no undo entry, not a change to save. */
  "model.orient": command(
    "display",
    (a) => ({ model: data<Model>("model.orient", record("model.orient", a).model) }),
    (_m, a) => a.model,
    { options: { undo: false, markDirty: false } },
  ),

  // -- Object properties (the properties panel)

  /** A pier or spandrel label (null clears it) on these frames and areas. */
  "objects.wallLabel": command(
    "analysis",
    (a): { kind: WallKind; label: string | null; frames?: string[]; areas?: string[] } => {
      const r = record("objects.wallLabel", a);
      return {
        kind: oneOf<WallKind>("objects.wallLabel", r.kind, ["pier", "spandrel"]),
        label: textOrNull("objects.wallLabel", r.label),
        frames: textsOr("objects.wallLabel", r.frames),
        areas: textsOr("objects.wallLabel", r.areas),
      };
    },
    (m, a) => assignWallLabel(m, a.kind, a.label, { ...(a.frames ? { frames: a.frames } : {}), ...(a.areas ? { areas: a.areas } : {}) }),
  ),
  /** The diaphragm (null: none) of these joints and areas. */
  "objects.diaphragm": command(
    "analysis",
    (a) => {
      const r = record("objects.diaphragm", a);
      return { nodes: texts("objects.diaphragm", r.nodes), areas: texts("objects.diaphragm", r.areas), diaphragm: textOrNull("objects.diaphragm", r.diaphragm) };
    },
    (m, a) => setDiaphragm(m, a.nodes, a.areas, a.diaphragm),
  ),
  /** One coordinate (axis 0, 1, 2: X, Y, Z) of these joints. */
  "joints.coordinate": command(
    "analysis",
    (a) => {
      const r = record("joints.coordinate", a);
      const axis = r.axis === 0 || r.axis === 1 || r.axis === 2 ? r.axis : bad("joints.coordinate");
      return { joints: texts("joints.coordinate", r.joints), axis, value: num("joints.coordinate", r.value) };
    },
    (m, a) =>
      moveNodes(m, a.joints, (n) => {
        const p = pos(n);
        p[a.axis] = a.value;
        return p;
      }),
  ),
  /** The six restraints of these joints. */
  "joints.restraints": command(
    "analysis",
    (a) => {
      const r = record("joints.restraints", a);
      return { joints: texts("joints.restraints", r.joints), flags: flags("joints.restraints", r.flags) };
    },
    (m, a) => setRestraints(m, a.joints, a.flags),
  ),
  /** Whether these joints and frames take part in the area mesh. */
  "objects.inMesh": command(
    "analysis",
    (a) => {
      const r = record("objects.inMesh", a);
      return { nodes: texts("objects.inMesh", r.nodes), frames: texts("objects.inMesh", r.frames), value: flag("objects.inMesh", r.value) };
    },
    (m, a) => setInMesh(m, a.nodes, a.frames, a.value),
  ),
  /** Whether these joints are special joints (kept by the mesh). */
  "joints.special": command(
    "analysis",
    (a) => {
      const r = record("joints.special", a);
      return { joints: texts("joints.special", r.joints), value: flag("joints.special", r.value) };
    },
    (m, a) => setSpecial(m, a.joints, a.value),
  ),
  /** The property (null: none) and, when given, the axes angle of these links. */
  "links.property": command(
    "analysis",
    (a): { links: string[]; property: string | null; angle?: number } => {
      const r = record("links.property", a);
      return { links: texts("links.property", r.links), property: textOrNull("links.property", r.property), angle: r.angle === undefined ? undefined : num("links.property", r.angle) };
    },
    (m, a) => setLinkProperty(m, a.links, a.property, a.angle),
  ),
  /** The section of these frames (null clears it); `material` is the frames' shown material: none gives them the first one. */
  "frames.section": command(
    "analysis",
    (a) => {
      const r = record("frames.section", a);
      return { frames: texts("frames.section", r.frames), section: textOrNull("frames.section", r.section), material: text("frames.section", r.material) };
    },
    (m, a) =>
      assignFrame(
        m,
        a.frames,
        a.section
          ? {
              section: a.section,
              ...(a.material ? {} : { material: m.materials[0]?.id ?? "" }),
            }
          : { section: "" },
      ),
  ),
  /** Other frame properties (material, type, angle ...) of these frames. */
  "frames.assign": command(
    "analysis",
    (a) => {
      const r = record("frames.assign", a);
      return { frames: texts("frames.assign", r.frames), patch: data<Parameters<typeof assignFrame>[2]>("frames.assign", r.patch) };
    },
    (m, a) => assignFrame(m, a.frames, a.patch),
  ),
  /** The line spring property (null: none) of these frames. */
  "frames.spring": command(
    "analysis",
    (a) => {
      const r = record("frames.spring", a);
      return { frames: texts("frames.spring", r.frames), spring: textOrNull("frames.spring", r.spring) };
    },
    (m, a) => assignLineSpring(m, a.frames, a.spring),
  ),
  /** Area properties (section, angle) of these areas. */
  "areas.assign": command(
    "analysis",
    (a) => {
      const r = record("areas.assign", a);
      return { areas: texts("areas.assign", r.areas), patch: data<Parameters<typeof assignArea>[2]>("areas.assign", r.patch) };
    },
    (m, a) => assignArea(m, a.areas, a.patch),
  ),
  /** The area spring property (null: none) of these areas. */
  "areas.spring": command(
    "analysis",
    (a) => {
      const r = record("areas.spring", a);
      return { areas: texts("areas.spring", r.areas), spring: textOrNull("areas.spring", r.spring) };
    },
    (m, a) => assignAreaSpring(m, a.areas, a.spring),
  ),
  /** Whether these floors are considered cracked. */
  "areas.cracking": command(
    "analysis",
    (a) => {
      const r = record("areas.cracking", a);
      return { areas: texts("areas.cracking", r.areas), value: flag("areas.cracking", r.value) };
    },
    (m, a) => setAreaCracking(m, a.areas, a.value),
  ),
  /** The load set (null: none) of these areas. */
  "areas.loadSet": command(
    "analysis",
    (a) => {
      const r = record("areas.loadSet", a);
      return { areas: texts("areas.loadSet", r.areas), loadSet: textOrNull("areas.loadSet", r.loadSet) };
    },
    (m, a) => assignLoadSet(m, a.areas, a.loadSet),
  ),

  // -- Settings saved in the model file that are not edits (no undo entry, results stay)

  /** Display units. */
  "settings.units": command(
    "display",
    (a) => ({ system: oneOf<UnitSystem>("settings.units", record("settings.units", a).system, ["SI", "MKS", "US"]) }),
    (m, a) => withUnits(m, a.system),
    noUndo,
  ),
  /** The cases set not to run (Analyze > Load Cases to Run); the model unchanged when the list is the same. */
  "settings.notRun": command(
    "display",
    (a) => ({ cases: texts("settings.notRun", record("settings.notRun", a).cases) }),
    (m, a) => {
      const model = setNotRun(m, a.cases);
      return JSON.stringify(model.not_run ?? []) !== JSON.stringify(m.not_run ?? []) ? model : m;
    },
    noUndo,
  ),

  // -- Stories and grids

  /** The story table and the grid table in one edit (either may be null); out: the story table's report, or null. */
  "storyGrid.set": commandOut(
    "analysis",
    (a): StoryGridArgs => {
      const r = record("storyGrid.set", a);
      const stories = r.stories === null ? null : dataList<StoryRow>("storyGrid.set", r.stories);
      let grid: StoryGridArgs["grid"] = null;
      if (r.grid !== null) {
        const g = record("storyGrid.set", r.grid);
        grid = { next: data<GridTableEdit["next"]>("storyGrid.set", g.next), glueX: pairs("storyGrid.set", g.glueX), glueY: pairs("storyGrid.set", g.glueY) };
      }
      return { stories, grid };
    },
    (m, a) => {
      let out = m;
      let storyEdit: StoryEdit | null = null;
      if (a.stories) {
        storyEdit = applyStoryTable(out, a.stories);
        out = storyEdit.model;
      }
      if (a.grid) out = applyGridTable(out, { next: a.grid.next, glueX: new Map(a.grid.glueX), glueY: new Map(a.grid.glueY) }, (storyEdit as StoryEdit | null)?.storyNames);
      return { model: out, out: storyEdit as StoryEdit | null };
    },
  ),

  /** Applies an edited model table change as one undo entry. */
  "table.apply": command(
    "analysis",
    (a): TableChange => {
      const r = record("table.apply", a);
      const table = text("table.apply", r.table);
      const rawSet = Array.isArray(r.set) ? r.set : bad("table.apply");
      const set = rawSet.map((item) => {
        const s = record("table.apply", item);
        return { key: text("table.apply", s.key), values: data<RowValues>("table.apply", s.values) };
      });
      const add = dataList<RowValues>("table.apply", r.add);
      const remove = texts("table.apply", r.remove);
      return { table, set, add, remove };
    },
    (m, a) => {
      const res = applyTableChange(m, a);
      if (!res.ok) throw new TableApplyError(res.errors);
      return res.model;
    },
    { keepSelection: false },
  ),

  /** Applies changes across multiple edited model tables as a single undo entry (STEP 25). */
  "table.applyMany": command(
    "analysis",
    (a): { changes: TableChange[] } => {
      const r = record("table.applyMany", a);
      const rawChanges = Array.isArray(r.changes) ? r.changes : bad("table.applyMany");
      const changes: TableChange[] = rawChanges.map((item) => {
        const c = record("table.applyMany", item);
        const table = text("table.applyMany", c.table);
        const rawSet = Array.isArray(c.set) ? c.set : bad("table.applyMany");
        const set = rawSet.map((si) => {
          const s = record("table.applyMany", si);
          return { key: text("table.applyMany", s.key), values: data<RowValues>("table.applyMany", s.values) };
        });
        const add = dataList<RowValues>("table.applyMany", c.add);
        const remove = texts("table.applyMany", c.remove);
        return { table, set, add, remove };
      });
      return { changes };
    },
    (m, a) => {
      const res = applyTableChanges(m, a.changes);
      if (!res.ok) throw new TableApplyError(res.errors);
      return res.model;
    },
    { keepSelection: false },
  ),
} satisfies Record<string, Command<any, any>>; // eslint-disable-line @typescript-eslint/no-explicit-any

export type CommandName = keyof typeof COMMANDS;
export type CommandArgs<N extends CommandName> = ReturnType<(typeof COMMANDS)[N]["check"]>;
export type CommandOut<N extends CommandName> = ReturnType<(typeof COMMANDS)[N]["apply"]>["out"];

type Entry<N extends CommandName> = Command<CommandArgs<N>, CommandOut<N>>;
const entry = <N extends CommandName>(name: N): Entry<N> => {
  const c = COMMANDS[name] as unknown as Entry<N> | undefined;
  if (!c) throw new EditError("err.commandArgs", { name });
  return c;
};

/** Runs a command on a model (pure), with its output: its arguments checked, then its edit. Throws an EditError when refused. */
export function applyCommandOut<N extends CommandName>(m: Model, name: N, args: CommandArgs<N>): { model: Model; out: CommandOut<N> } {
  const c = entry(name);
  return c.apply(m, c.check(args));
}

/** Runs a command on a model (pure): its arguments checked, then its edit. Throws an EditError when refused. */
export function applyCommand<N extends CommandName>(m: Model, name: N, args: CommandArgs<N>): Model {
  return applyCommandOut(m, name, args).model;
}

/**
 * Runs a command on the open model through the store's edit, with its output (null when refused: the refusal is
 * shown as the edit's message). An analysis command is one undo entry and clears the results.
 */
export function runCommandOut<N extends CommandName>(name: N, args: CommandArgs<N>): { out: CommandOut<N> } | null {
  const c = entry(name);
  let out: CommandOut<N> | undefined;
  const ok = useStore.getState().edit(
    (m) => {
      const r = applyCommandOut(m, name, args);
      out = r.out;
      return r.model;
    },
    c.keepSelection,
    c.affects !== "analysis",
    c.options,
  );
  return ok ? { out: out as CommandOut<N> } : null;
}

/** Runs a command on the open model through the store's edit (see `runCommandOut`). True when it was applied. */
export function runCommand<N extends CommandName>(name: N, args: CommandArgs<N>): boolean {
  return runCommandOut(name, args) !== null;
}
