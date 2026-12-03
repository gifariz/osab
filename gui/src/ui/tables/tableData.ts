// Display > Tables: what each table holds. Model tables come from the model; result tables from the
// chosen cases (a Case column first when a table has a set of rows per case).

import { messageText, t, type Key } from "../../i18n";
import { DECK_TYPES, PROPERTY_TYPE_KEYS, sectionWeight } from "../../model/deck";
import { MATERIAL_TYPES, materialType } from "../../model/materials";
import { objectTypes, typeName } from "../../model/objectTypes";
import { endOffsets, offsetText } from "../../model/offsets";
import { springsOf } from "../../model/ops";
import { sectionAreaModifiers } from "../../model/modifiers";
import { AREA_MODIFIERS, FRAME_MODIFIERS, LINK_DIRS, type Asce716, type CaseResult, type DiaphragmMotion, type Group, type Id, type Material, type Model, type ResultKind, type Results, type SpectrumFunction } from "../../model/types";
import { areaMeshText } from "../../model/storedMesh";
import { insertionText } from "../../model/insertion";
import { resultLabel, stepCell } from "../../scene/buildResultsScene";
import { SHAPES, sectionShape } from "../../model/sectionShapes";
import type { UnitFormat } from "../../units/display";
import type { Quantity } from "../../units/units";

export type TableId =
  | "displacements"
  | "reactions"
  | "forces"
  | "linkForces"
  | "areaForces"
  | "joints"
  | "groups"
  | "groupAssignments"
  | "materials"
  | "frameSections"
  | "frames"
  | "springs"
  | "links"
  | "areas"
  | "areaSections"
  | "deckSections"
  | "springProps"
  | "linkProps"
  | "areaLoads"
  | "loadPatterns"
  | "loadCases"
  | "windLoads"
  | "frameModifiers"
  | "areaModifiers"
  | "meshJoints"
  | "meshElements"
  | "modalPeriods"
  | "modalRatios"
  | "modalLoadParticipation"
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
      { label: "tbl.group.properties", items: ["materials", "frameSections", "areaSections", "deckSections", "springProps", "linkProps", "frameModifiers", "areaModifiers", "spectrumFunctions", "pierLabels", "spandrelLabels"] },
      { label: "tbl.group.connectivity", items: ["joints", "frames", "areas", "links", "springs", "groups", "groupAssignments", "wallLabelAssignments"] },
      { label: "tbl.group.loads", items: ["loadPatterns", "loadCases", "spectrumCases", "areaLoads", "windLoads"] },
    ],
  },
  {
    label: "tbl.group.results",
    items: [
      { label: "tbl.group.joints", items: ["displacements", "reactions", "jointDrifts", "unstableJoints"] },
      { label: "tbl.group.elements", items: ["forces", "linkForces", "areaForces", "beamDesign"] },
      { label: "tbl.group.structure", items: ["baseReactions", "storyDrifts", "storyForces", "lateralLoads", "windResponse", "centres", "diaphragmCm", "diaphragmAccelerations"] },
      { label: "tbl.group.walls", items: ["pierForces", "spandrelForces", "pierSections", "spandrelSections"] },
      { label: "tbl.group.modal", items: ["modalPeriods", "modalRatios", "modalLoadParticipation", "modalDiaphragmCm"] },
      { label: "tbl.group.mesh", items: ["meshJoints", "meshElements"] },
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
  springs: "tbl.springs",
  links: "tbl.links",
  areas: "tbl.areas",
  materials: "tbl.materials",
  areaSections: "tbl.areaSections",
  deckSections: "tbl.deckSections",
  springProps: "tbl.springProps",
  linkProps: "tbl.linkProps",
  areaLoads: "tbl.areaLoads",
  loadPatterns: "tbl.loadPatterns",
  loadCases: "tbl.loadCases",
  windLoads: "tbl.windLoads",
  frameModifiers: "tbl.frameModifiers",
  areaModifiers: "tbl.areaModifiers",
  spectrumFunctions: "tbl.spectrumFunctions",
  spectrumCases: "tbl.spectrumCases",
  displacements: "tbl.displacements",
  reactions: "tbl.reactions",
  forces: "tbl.forces",
  linkForces: "tbl.linkForces",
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
export const CASE_TABLES: TableId[] = ["displacements", "reactions", "forces", "linkForces", "areaForces", "baseReactions", "storyDrifts", "jointDrifts", "storyForces", "diaphragmCm", "diaphragmAccelerations", "lateralLoads", "windResponse", "pierForces", "spandrelForces"];

/** The kind of results each value table needs (fetched when the tables open); the others read the cases' summaries. */
export const TABLE_KINDS: Partial<Record<TableId, ResultKind>> = {
  displacements: "primary",
  reactions: "primary",
  forces: "frames",
  linkForces: "frames",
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

/** Tables filtered by the chosen load patterns. */
export const PATTERN_TABLES: TableId[] = ["loadPatterns", "areaLoads", "windLoads"];

/** Whether a table has anything to show for this model and these results (the tree lists only these). */
export function hasTable(id: TableId, m: Model, r: Results | null): boolean {
  const hasAreas = m.areas.length > 0 || m.area_sections.length > 0;
  switch (id) {
    case "spectrumFunctions":
      return !!m.spectrum_functions?.length;
    case "spectrumCases":
      return !!m.spectrum_cases?.length;
    case "windLoads":
      return m.load_patterns.some((p) => p.wind_loads?.length);
    case "areas":
    case "areaSections":
    case "areaModifiers":
    case "areaLoads":
      return hasAreas;
    case "deckSections":
      return m.area_sections.some((s) => s.deck);
    case "springs":
      return m.springs.length > 0;
    case "groups":
    case "groupAssignments":
      return !!m.groups?.length;
    case "springProps":
      return !!(m.line_spring_props?.length || m.area_spring_props?.length);
    case "links":
      return m.links.length > 0;
    case "linkProps":
      return !!m.link_properties?.length;
    case "displacements":
    case "reactions":
    case "forces":
    case "baseReactions":
      return !!r;
    case "linkForces":
      return !!r && m.links.length > 0;
    case "areaForces":
      return !!r && m.areas.length > 0;
    case "storyDrifts":
    case "jointDrifts":
    case "storyForces":
      return !!r && (!!r.has_stories || r.cases.some((c) => c.story_drifts?.length));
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
      return !!r?.modal?.modes.some((m) => m.diaphragm_cm?.length);
    case "unstableJoints":
      return !!r?.instabilities?.length;
    case "pierLabels":
      return !!m.pier_labels?.length;
    case "spandrelLabels":
      return !!m.spandrel_labels?.length;
    case "wallLabelAssignments":
      return [...m.frames, ...m.areas].some((o) => o.pier || o.spandrel);
    case "pierForces":
      return !!r && (!!r.has_piers || r.cases.some((c) => c.pier_forces?.length));
    case "spandrelForces":
      return !!r && (!!r.has_spandrels || r.cases.some((c) => c.spandrel_forces?.length));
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
      return !!r?.modal?.load_participation?.length;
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
  const caseCells = (c: CaseResult): (string | number)[] => (steps ? [c.id, stepCell(c)] : [resultLabel(c)]);
  /** Rows of every chosen case, each with the case (and step) first. */
  const perCase = (of: (c: CaseResult) => (string | number)[][], list = ctx.cases) => list.flatMap((c) => of(c).map((r) => [...caseCells(c), ...r]));
  let head: string[] = [];
  let rows: (string | number)[][] = [];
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
      rows = perCase((c) => (c.shells ?? []).flatMap((s) => s.corners.map((k) => [s.area, s.element, k.node, k.F11, k.F22, k.F12, k.M11, k.M22, k.M12, k.V13, k.V23])));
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
      rows = perCase((c) => c.displacements.map((d) => [d.node, d.ux, d.uy, d.uz, d.rx, d.ry, d.rz]));
      break;
    case "reactions":
      head = [t("col.joint"), ...["FX", "FY", "FZ"].map((d) => col(d, "force")), ...["MX", "MY", "MZ"].map((d) => col(d, "moment"))];
      qs = [null, "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase((c) => c.reactions.map((r) => [r.node, r.fx, r.fy, r.fz, r.mx, r.my, r.mz]));
      break;
    case "forces":
      head = [t("col.frame"), t("col.station", { unit: U.label("distance") }), ...["P", "V2", "V3"].map((d) => col(d, "force")), ...["T", "M2", "M3"].map((d) => col(d, "moment"))];
      qs = [null, "distance", "force", "force", "force", "moment", "moment", "moment"];
      rows = perCase((c) => c.frames.flatMap((e) => e.stations.map((s) => [e.element, s.x, s.P, s.V2, s.V3, s.T, s.M2, s.M3])));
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
      head = [t("col.mode"), t("col.period"), t("col.frequency"), t("col.circular"), t("col.eigenvalue")];
      // A static mode of a Ritz case has no period.
      rows = (results?.modal?.modes ?? []).map((md) =>
        md.static_mode ? [md.mode, t("col.staticMode"), "", "", ""] : [md.mode, md.period, md.frequency, md.circular_frequency, md.eigenvalue],
      );
      break;
    case "modalRatios":
      head = [t("col.mode"), t("col.period"), "UX", "UY", "UZ", t("col.sum", { d: "UX" }), t("col.sum", { d: "UY" }), t("col.sum", { d: "UZ" }), "RX", "RY", "RZ", t("col.sum", { d: "RX" }), t("col.sum", { d: "RY" }), t("col.sum", { d: "RZ" })];
      rows = (results?.modal?.modes ?? []).map((md) => [md.mode, md.static_mode ? t("col.staticMode") : md.period, ...md.mass_ratio.slice(0, 3), ...md.sum_mass_ratio.slice(0, 3), ...md.mass_ratio.slice(3), ...md.sum_mass_ratio.slice(3)]);
      break;
    case "modalLoadParticipation":
      head = [t("col.type"), t("col.item"), t("col.staticPercent"), t("col.dynamicPercent")];
      rows = (results?.modal?.load_participation ?? []).map((l) => [l.kind === "acceleration" ? t("col.acceleration") : t("col.loadPattern"), l.name, l.static_percent, l.dynamic_percent]);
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
        ...(id === "modalDiaphragmCm" ? [t("col.mode")] : []),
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
      qs = [...(id === "modalDiaphragmCm" ? [null] : []), null, null, "displacement", "displacement", "rotation", null, "distance", "distance", "distance", "mass", "mass", "rotationalInertia"];
      rows =
        id === "modalDiaphragmCm"
          ? (results?.modal?.modes ?? []).flatMap((md) => (md.diaphragm_cm ?? []).map((d) => [md.mode, ...cells(d)]))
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
      rows = perCase((c) => (c.links ?? []).flatMap((e) => e.stations.map((s) => [e.element, s.x, s.P, s.V2, s.V3, s.T, s.M2, s.M3])));
      break;
  }
  if (CASE_TABLES.includes(id) && id !== "baseReactions") {
    head = [t("col.case"), ...(steps ? [t("col.step")] : []), ...head];
    qs = [null, ...(steps ? [null] : []), ...qs];
  }
  return { head, qs, rows };
}
