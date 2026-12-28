// Results -> drawing data: deformed shape, member and link force diagrams, shell force contours, support
// and spring reactions. Uses the solver's own local axes and values, so nothing here re-derives the mechanics.

import { accStatusLabel } from "./acceptanceWords";
import { fmt } from "./format";
import { stageAbsentSets, stageResultContext } from "../model/stages";
import { stageStepLabel } from "./stageLabels";
import { t } from "../i18n";
import { centroid } from "../model/area";
import { add, localAxes, pos, scale, sub } from "../model/geometry";
import { modalResultsFor } from "../model/caseSet";
import { withStories } from "../model/ops";
import type { AcceptanceResults, CaseResult, Component, ComponentRatio, ComponentValues, Disp, ElementResult, Frame, Id, Model, ModeShape, Results, ShellResult, ShellView, StepTable, Vec3 } from "../model/types";
import type { HingeBandSource } from "../state/slices/display";
import type { DisplayMode, ViewSpec } from "../state/store";
import { endOffsets } from "../model/offsets";
import { CONTOUR_COLORS, addAreaFace, areaCorners, contourMesh, rampColor, shellCornerValues, shellThickness } from "./areas";
import { frameQuantity, modelUnits, shellQuantity } from "../units/display";
import { areaOf, frameOf, nodeOf } from "./lookup";
import { cornersOf, filteredOut, jointPositions } from "./mesh";
import { RESULT_COLORS } from "./palette";
import { CUBIC_SEGMENTS, cubicPoints } from "./cubic";
import { historyScale, playable, stepContourValue, type ContourComponent } from "../model/historyPlayback";
import { swingContour, swingRange } from "./contourSwing";
import { emptyScene, type PickRef, type SceneData, type SceneLine } from "./types";
import { inView } from "./view";

export { RESULT_COLORS };

export interface ResultsSceneOptions {
  view: ViewSpec;
  /**
   * Deformed, mode and buckling shapes: frames as cubic curves from their pieces' end displacements and rotations
   * (`cubicPoints`); off or missing: straight lines through the stations (deformed) or between joints (modes).
   */
  cubic?: boolean;
  /**
   * A deformed shape animated: its points carry their displacement (`motion`), which the view swings. Only then (a
   * large model's drawing stays lighter otherwise); mode and buckling shapes always carry it.
   */
  animate?: boolean;
  /**
   * A history case played (Display > Deformed, Animate; `historyScene`): the joints of its steps' values in order,
   * the largest displacement over the history (its one scale) and the values of the step drawn first.
   */
  history?: { joints: Id[]; peak: number; first: Float32Array; ranges?: Record<ContourComponent, { min: number; max: number }> | null };
  mode: DisplayMode;
  caseId: string | null;
  component: Component;
  /** Multiplies the automatic scale. */
  scale: number;
  /** Display > Mode Shape: the mode drawn (1-based). */
  modeNumber?: number;
  /** The modal case whose mode is drawn (null or absent: the first). */
  modeCase?: Id | null;
  /** Display > Buckled Shape: the buckling case (null or absent: the first) and its mode (1-based). */
  bucklingCase?: Id | null;
  bucklingMode?: number;
  showValues: boolean;
  tensionSide: boolean;
  /** Typical model length (bounds diagonal). */
  size: number;
  /** Objects not drawn (View > Hide). */
  hidden?: { nodes?: string[]; frames?: string[]; links?: string[]; areas?: string[] };
  /** Cracked factors shown in "cracked" mode: of local direction 1 or 2 (missing: 1). */
  crackedDir?: "m11" | "m22";
  /** "bottom" or "top": the designed bars on that face instead of the factors (of floors, per unit width, or beams). */
  crackedShow?: "factors" | "bottom" | "top";
  /** Designed bars of the floors or the beams (missing: floors; see `crackedBars`). */
  crackedOf?: "floors" | "beams";
  /** Shell force contour shown in "shells" mode, and whether it is averaged at joints. */
  shellComponent?: ShellView;
  averaged?: boolean;
  /** View > Show Object Types: types not drawn ("frame:column", "area:opening"…). */
  hiddenTypes?: string[];
  /** Decimals of the values written (null or missing: automatic). */
  decimals?: number | null;
  /** Reaction components drawn (FX … MZ; missing: all). */
  reactionComponents?: string[];
  /** The colour range of shell contours (missing: from the values shown). */
  contourRange?: { min: number; max: number } | null;
  /** Deformed shape: areas coloured by a displacement (|U| or one direction), or plain (missing / "none"). */
  deformedContour?: DeformedContour;
  /** Engine-evaluated acceptance results (for Display > Hinge States). */
  acceptance?: AcceptanceResults | null;
  /** True when fetching acceptance failed for the current run. */
  acceptanceFailed?: boolean;
  /** Display > Hinge States: record-set status band source (null: active case). */
  hingeBand?: HingeBandSource | null;
  /** Step table of the active staged case (for stage thickness / stress rules). */
  stageTable?: StepTable | null;
}

/** What colours the deformed areas: nothing, the size of the displacement, or one of its directions. */
export type DeformedContour = "none" | "U" | "UX" | "UY" | "UZ";

/** A joint's displacement in the chosen contour. */
const contourValue = (d: { ux: number; uy: number; uz: number }, c: DeformedContour) =>
  c === "U" ? Math.hypot(d.ux, d.uy, d.uz) : c === "UX" ? d.ux : c === "UY" ? d.uy : d.uz;

export interface ResultsScene {
  scene: SceneData;
  /** Largest magnitude shown (displacement or force component), for the legend. */
  maxValue: number;
  /** Colour range of shell contours. */
  legend?: { min: number; max: number };
  /** Discrete legend for Display > Hinge States. */
  hingeLegend?: { label: string; color: string }[];
  /** Deformed shape: every joint shown (object and mesh joints) where it is drawn (`at`), its own position (`p`)
   * and its displacement. */
  joints?: { id: string; at: Vec3; p: Vec3; d: Disp }[];
  /**
   * Member forces: each output station's value where hovering snaps to it (at the diagram's tip, halfway and on the
   * member), with its member, its distance from end I and the component.
   */
  stations?: DiagramStation[];
  /**
   * Contours on a swinging shape: how their colours follow the swing factor (`swingRamp`); missing: the colours stay
   * as built (a shape that does not swing, a played history, which recolours each step itself).
   */
  contourSwing?: { size: boolean; low: number };
  /** A played history case: puts a step's values (six per joint, in the joints' order) into the items' motion. */
  play?: (u: Float32Array) => void;
}

/** An output station of a member force diagram, where hovering shows its value. */
export interface DiagramStation {
  at: Vec3;
  kind: "frame" | "link";
  id: Id;
  x: number;
  component: Component;
  v: number;
}

/** Diagram direction for a component: local 2 for P, V2, T, M3; local 3 for V3, M2. */
export function diagramAxis(c: Component): 1 | 2 {
  return c === "V3" || c === "M2" ? 2 : 1;
}

/**
 * Sign of the offset along the diagram axis for a positive value. Moments go on the tension side
 * by default: positive M3 compresses the +2 face, so it is drawn towards -2 (and M2
 * towards -3). Other components are drawn towards the positive axis.
 */
export function diagramSign(c: Component, tensionSide: boolean): 1 | -1 {
  if (c === "M3" || c === "M2") return tensionSide ? -1 : 1;
  return 1;
}

const stationPoint = (m: Model, er: ElementResult, x: number): Vec3 | null => {
  const a = nodeOf(m, er.nodes[0]);
  return a ? add(pos(a), scale(er.axes[0], x)) : null;
};

/** Members and rigid links of a load case (links have the same result fields as members). */
export function resultMembers(c: CaseResult): { er: ElementResult; kind: "frame" | "link" }[] {
  return [...c.frames.map((er) => ({ er, kind: "frame" as const })), ...(c.links ?? []).map((er) => ({ er, kind: "link" as const }))];
}

const elementInView = (m: Model, er: ElementResult, o: ResultsSceneOptions, kind: "frame" | "link") => {
  if (hiddenSet(kind === "link" ? o.hidden?.links : o.hidden?.frames).has(er.element)) return false;
  const a = nodeOf(m, er.nodes[0]);
  const b = nodeOf(m, er.nodes[1]);
  return !!a && !!b && inView(pos(a), o.view) && inView(pos(b), o.view);
};

const nodeShown = (id: string, p: Vec3, o: ResultsSceneOptions) => !hiddenSet(o.hidden?.nodes).has(id) && inView(p, o.view);

/** The ids of a hidden list as a set (made once per list). */
const hiddenSets = new WeakMap<string[], Set<string>>();
const noIds = new Set<string>();
function hiddenSet(ids: string[] | undefined): Set<string> {
  if (!ids?.length) return noIds;
  let s = hiddenSets.get(ids);
  if (!s) hiddenSets.set(ids, (s = new Set(ids)));
  return s;
}

/** Key of a result in the case selectors: the id, plus "|max" or "|min" for an envelope's steps. */
export const resultKey = (c: CaseResult) => (c.step !== undefined ? `${c.id}|${c.step}` : c.id);

/** Name shown for a result: the case or combination id, with (Max) / (Min) for an envelope or stage label for a staged case. */
export const resultLabel = (c: CaseResult, model?: Model | null, table?: StepTable | null) => {
  if (c.step === undefined) return c.id;
  if (typeof c.step === "number") {
    if (c.steps?.coordinate === "stage" && table) {
      return `${c.id} (${stageStepLabel({ model, caseId: c.id, table, stepNumber: c.step })})`;
    }
    return t("res.step", { id: c.id, step: c.step });
  }
  return t(c.step === "max" ? "res.max" : "res.min", { id: c.id });
};

/** The step of a result as a table cell: Max, Min, the stage label or step number, or empty. */
export const stepCell = (c: CaseResult, model?: Model | null, table?: StepTable | null): string | number => {
  if (c.step === undefined) return "";
  if (typeof c.step === "number") {
    if (c.steps?.coordinate === "stage" && table) {
      return stageStepLabel({ model, caseId: c.id, table, stepNumber: c.step });
    }
    return c.step;
  }
  return t(c.step === "max" ? "col.stepMax" : "col.stepMin");
};

/** Index of the result with this key (or plain id), else of the first one (-1: no results). */
export function caseIndex(r: Results, key: string | null): number {
  const i = r.cases.findIndex((c) => resultKey(c) === key);
  const j = i >= 0 ? i : r.cases.findIndex((c) => c.id === key);
  return j >= 0 ? j : r.cases.length ? 0 : -1;
}

/** The result with this key (or plain id), else the first one. */
export function caseOf(r: Results, key: string | null): CaseResult | undefined {
  return r.cases[caseIndex(r, key)];
}

/** The diaphragms' centres of mass (CM) and rigidity (CR) at the story a plan view shows. */
function addCentres(scene: SceneData, m: Model, r: Results, view: ViewSpec) {
  if (view.kind !== "plan") return;
  const stories = withStories(m).stories ?? [];
  for (const c of r.diaphragm_centers ?? []) {
    const z = stories.find((s) => s.id === c.story)?.z;
    if (z === undefined || Math.abs(z - view.at) > 1e-6) continue;
    for (const [x, y, color, key] of [
      [c.xcm, c.ycm, RESULT_COLORS.centreMass, "vp.centreMass"],
      [c.xcr, c.ycr, RESULT_COLORS.centreRigidity, "vp.centreRigidity"],
    ] as const) {
      if (x === null || x === undefined || y === null || y === undefined) continue;
      scene.points.push({ position: [x, y, z], color, size: 10 });
      scene.labels.push({ position: [x, y, z], text: t(key, { id: c.diaphragm }), className: "lbl-centre" });
    }
  }
}

export function buildResultsScene(m: Model, r: Results, options: ResultsSceneOptions): ResultsScene {
  const scene = emptyScene();
  if (options.mode === "modes") return modeShape(scene, m, r, options);
  if (options.mode === "buckling") return bucklingShape(scene, m, r, options);
  // Centres of mass and rigidity: on the model view only, not on result views.
  if (options.mode === "model") addCentres(scene, m, r, options.view);
  const c = caseOf(r, options.caseId);
  if (!c || options.mode === "model") return { scene, maxValue: 0 };
  // Objects of the types filtered out are treated as hidden.
  const out = filteredOut(m, options.hiddenTypes);
  const o: ResultsSceneOptions = {
    ...options,
    hidden: { ...options.hidden, frames: [...(options.hidden?.frames ?? []), ...out.frames], areas: [...(options.hidden?.areas ?? []), ...out.areas] },
  };
  if (o.mode === "deformed" && o.history && playable(c)) return historyScene(scene, m, r, o, o.history);
  if (o.mode === "deformed") return deformed(scene, m, r, c, o);
  if (o.mode === "forces") return forces(scene, m, c, o);
  if (o.mode === "shells") return shells(scene, m, r, c, o);
  if (o.mode === "cracked") return crackedFactors(scene, m, r, c, o);
  if (o.mode === "hinges") return hingeStates(scene, m, r, c, o);
  if (o.mode === "lateral") return lateralLoads(scene, m, c, o);
  return reactions(scene, m, c, o);
}

/** Colour for limit state `index` (0..total-1) from the theme's existing contour scale (green to red). */
export function hingeLimitColor(index: number, total: number): string {
  if (total <= 1) return CONTOUR_COLORS[2];
  const start = total <= 8 ? 9 : 12;
  const end = 2;
  const k = Math.round(start - (index * (start - end)) / (total - 1));
  return CONTOUR_COLORS[Math.max(end, Math.min(start, k))];
}

function hingeStates(scene: SceneData, m: Model, r: Results, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const hiddenFrames = hiddenSet(o.hidden?.frames);
  const hiddenLinks = hiddenSet(o.hidden?.links);
  const absent = stageAbsentSets(m, r, c, o.stageTable);
  const limitStates = (m.limit_states ?? []).map((ls) => ls.id);
  const offsets = endOffsets(m);

  // Record-set status band colouring (A2): frame hinges, links, and fiber-wall panels coloured by worst band reached.
  if (o.hingeBand) {
    if (!limitStates.length) {
      return { scene, maxValue: 0, hingeLegend: [{ label: t("hinge.noLimits"), color: RESULT_COLORS.link }] };
    }
    const rsBand = o.acceptance?.bands?.find((b) => b.over === o.hingeBand!.over);
    if (o.acceptanceFailed || !rsBand) {
      return { scene, maxValue: 0, hingeLegend: [{ label: t("hinge.notAvailable"), color: RESULT_COLORS.failed }] };
    }
    if (rsBand.status !== "ok") {
      return { scene, maxValue: 0, hingeLegend: [{ label: accStatusLabel(rsBand.status), color: RESULT_COLORS.failed }] };
    }

    const hingeWorst = new Map<string, number>();
    const linkWorst = new Map<string, number>();
    const wallWorst = new Map<string, number>();
    const bump = (map: Map<string, number>, key: string, idx: number) => {
      const prev = map.get(key);
      if (prev === undefined || idx > prev) map.set(key, idx);
    };

    const bandSrc = o.hingeBand;
    for (const cb of rsBand.components ?? []) {
      let bandId: Id | null | undefined;
      if ("stat" in bandSrc) {
        const stat = bandSrc.stat;
        bandId = cb.set.find((s) => s.statistic === stat)?.band;
      } else {
        const record = bandSrc.record;
        bandId = cb.records.find((rc) => rc.case === record)?.band;
      }
      if (bandId === undefined) continue;
      const idx = bandId === null ? -1 : limitStates.indexOf(bandId);
      if (cb.kind === "hinge" && cb.hinge !== undefined) {
        bump(hingeWorst, `${cb.element}|${cb.hinge}`, idx);
      } else if (cb.kind === "link") {
        bump(linkWorst, cb.element, idx);
      } else if (cb.kind === "wall_fiber") {
        bump(wallWorst, cb.element, idx);
      }
    }

    const bandColor = (idx: number) => (idx < 0 ? RESULT_COLORS.failed : hingeLimitColor(idx, limitStates.length));

    // Frame hinges (components without limits are skipped).
    for (const f of m.frames) {
      if (hiddenFrames.has(f.id) || absent?.frames.has(f.id) || !f.hinges?.length) continue;
      const ni = nodeOf(m, f.nodes[0]);
      const nj = nodeOf(m, f.nodes[1]);
      if (!ni || !nj) continue;
      const pa = pos(ni);
      const pb = pos(nj);
      const d = sub(pb, pa);
      const len = Math.hypot(d[0], d[1], d[2]);
      const [oi, oj] = offsets.get(f.id) ?? [0, 0];
      const clearStart = len > 0 && oi + oj < len ? add(pa, scale(d, oi / len)) : pa;
      const clearEnd = len > 0 && oi + oj < len ? add(pb, scale(d, -oj / len)) : pb;
      const clearSpan = sub(clearEnd, clearStart);
      for (let hingeIdx = 0; hingeIdx < f.hinges.length; hingeIdx++) {
        const idx = hingeWorst.get(`${f.id}|${hingeIdx}`);
        if (idx === undefined) continue;
        const p = add(clearStart, scale(clearSpan, f.hinges[hingeIdx].at ?? 0.5));
        if (!inView(p, o.view)) continue;
        scene.points.push({ position: p, color: bandColor(idx), size: 10, pick: { kind: "frame", id: f.id } });
      }
    }

    // Links (components without limits are skipped).
    for (const l of m.links) {
      if (hiddenLinks.has(l.id) || absent?.links.has(l.id)) continue;
      const idx = linkWorst.get(l.id);
      if (idx === undefined) continue;
      const ni = nodeOf(m, l.nodes[0]);
      const nj = nodeOf(m, l.nodes[1]);
      if (!ni || !nj) continue;
      const pa = pos(ni);
      const pb = pos(nj);
      if (!inView(pa, o.view) || !inView(pb, o.view)) continue;
      const col = bandColor(idx);
      scene.lines.push({ a: pa, b: pb, color: col, width: 5, pick: { kind: "link", id: l.id } });
      scene.points.push({ position: add(pa, scale(sub(pb, pa), 0.5)), color: col, size: 8, pick: { kind: "link", id: l.id } });
    }

    // Fiber-wall panels (components without limits are skipped).
    for (const a of m.areas) {
      if (absent?.areas.has(a.id)) continue;
      const idx = wallWorst.get(a.id);
      if (idx === undefined) continue;
      const p = shownArea(m, o, a.id, a.nodes);
      if (!p) continue;
      const col = bandColor(idx);
      addAreaFace(scene, p, col, 0.55, col, 2, false, { kind: "area", id: a.id });
    }

    const hingeLegend = [
      { label: t("hinge.belowFirst", { first: limitStates[0] }), color: RESULT_COLORS.failed },
      ...limitStates.map((id, i) => ({ label: id, color: hingeLimitColor(i, limitStates.length) })),
    ];
    return { scene, maxValue: 0, hingeLegend };
  }

  const propById = new Map((m.hinge_properties ?? []).map((p) => [p.id, p]));
  const hingeHasLimits = (propId: string) => {
    const lim = propById.get(propId)?.limits;
    return !!lim && Object.keys(lim).length > 0;
  };
  const hasLimits = limitStates.length > 0 && (m.hinge_properties ?? []).some((p) => p.limits && Object.keys(p.limits).length > 0);

  const compByHinge = new Map<string, ComponentValues>();
  const hingeLinks = r.mesh?.hinge_links;
  if (hingeLinks && c.components?.length) {
    for (const row of c.components) {
      const ref = hingeLinks[row.element];
      if (ref) compByHinge.set(`${ref[0]}|${ref[1]}`, row);
    }
  }

  const accByHinge = new Map<string, ComponentRatio[]>();
  const accCase = o.acceptance?.cases.find((x) => x.case === c.id);
  for (const row of accCase?.components ?? []) {
    if (row.kind !== "hinge" || row.hinge === undefined) continue;
    const key = `${row.element}|${row.hinge}`;
    const list = accByHinge.get(key) ?? [];
    list.push(row);
    accByHinge.set(key, list);
  }
  const unavailable = hasLimits && (!!o.acceptanceFailed || !accCase);
  let anyNoLimits = false;

  for (const f of m.frames) {
    if (hiddenFrames.has(f.id) || absent?.frames.has(f.id) || !f.hinges?.length) continue;
    const ni = nodeOf(m, f.nodes[0]);
    const nj = nodeOf(m, f.nodes[1]);
    if (!ni || !nj) continue;
    const pa = pos(ni);
    const pb = pos(nj);
    const d = sub(pb, pa);
    const len = Math.hypot(d[0], d[1], d[2]);
    const [oi, oj] = offsets.get(f.id) ?? [0, 0];
    const clearStart = len > 0 && oi + oj < len ? add(pa, scale(d, oi / len)) : pa;
    const clearEnd = len > 0 && oi + oj < len ? add(pb, scale(d, -oj / len)) : pb;
    const clearSpan = sub(clearEnd, clearStart);
    for (let hingeIdx = 0; hingeIdx < f.hinges.length; hingeIdx++) {
      const h = f.hinges[hingeIdx];
      const p = add(clearStart, scale(clearSpan, h.at ?? 0.5));
      if (!inView(p, o.view)) continue;
      let color = RESULT_COLORS.failed;
      const key = `${f.id}|${hingeIdx}`;
      const comp = compByHinge.get(key);
      const ratios = accByHinge.get(key) ?? [];
      if (hasLimits) {
        if (unavailable) {
          color = RESULT_COLORS.failed;
        } else if (!hingeHasLimits(h.property)) {
          anyNoLimits = true;
          color = RESULT_COLORS.link;
        } else if (ratios.length > 0) {
          let passed = -1;
          if (typeof c.step === "number") {
            if (comp) {
              for (const row of ratios) {
                const demand = row.sign === "+" ? comp.plastic : -comp.plastic;
                if (demand > row.limit) {
                  const idx = limitStates.indexOf(row.limit_state);
                  if (idx > passed) passed = idx;
                }
              }
            }
          } else {
            for (const row of ratios) {
              if (row.exceeds || row.usage_ratio > 1) {
                const idx = limitStates.indexOf(row.limit_state);
                if (idx > passed) passed = idx;
              }
            }
          }
          if (passed >= 0) color = hingeLimitColor(passed, limitStates.length);
        }
      } else {
        if (comp && comp.plastic !== 0) color = RESULT_COLORS.negative;
      }
      scene.points.push({ position: p, color, size: 10, pick: { kind: "frame", id: f.id } });
    }
  }

  const hingeLegend = !hasLimits
    ? [
        { label: t("hinge.elastic"), color: RESULT_COLORS.failed },
        { label: t("hinge.yielded"), color: RESULT_COLORS.negative },
      ]
    : unavailable
      ? [{ label: t("hinge.notAvailable"), color: RESULT_COLORS.failed }]
      : [
          { label: t("hinge.belowFirst", { first: limitStates[0] }), color: RESULT_COLORS.failed },
          ...limitStates.map((id, i) => ({ label: id, color: hingeLimitColor(i, limitStates.length) })),
          ...(anyNoLimits ? [{ label: t("hinge.noLimits"), color: RESULT_COLORS.link }] : []),
        ];
  return { scene, maxValue: 0, hingeLegend };
}

/**
 * The automatic lateral loads the case applied (code seismic and wind patterns): each row of its table at the point
 * it acts at, (x, y) at its story's level, with an arrow for FX and FY and a double arrow for MZ, drawn at a fixed
 * size on screen like reactions, and the values written beside it (the pattern first when the case has several).
 */
function lateralLoads(scene: SceneData, m: Model, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const rows = c.lateral_loads ?? [];
  const z = new Map((withStories(m).stories ?? []).map((s) => [s.id, s.z]));
  const several = new Set(rows.map((l) => l.pattern)).size > 1;
  const U = modelUnits(m);
  let max = 0;
  for (const l of rows) max = Math.max(max, Math.abs(l.fx), Math.abs(l.fy));
  const len = 1;
  for (const l of rows) {
    const h = z.get(l.story);
    if (h === undefined) continue;
    const p: Vec3 = [l.x, l.y, h];
    if (!inView(p, o.view)) continue;
    const all = Math.max(Math.abs(l.fx), Math.abs(l.fy), Math.abs(l.mz));
    scene.points.push({ position: p, color: RESULT_COLORS.lateral, size: 8 });
    const texts: string[] = several ? [l.pattern] : [];
    for (const [k, v] of [l.fx, l.fy].entries()) {
      if (v === 0 || Math.abs(v) <= 1e-9 * all) continue;
      const d: Vec3 = [0, 0, 0];
      d[k] = Math.sign(v);
      scene.arrows.push({ tail: add(p, scale(d, -len)), head: p, color: RESULT_COLORS.lateral, anchor: p });
      texts.push(`${k ? "FY" : "FX"} ${U.num(v, "force", o.decimals, all)}`);
    }
    if (l.mz !== 0 && Math.abs(l.mz) > 1e-9 * all) {
      scene.arrows.push({ tail: p, head: add(p, [0, 0, Math.sign(l.mz) * len * 0.8]), color: RESULT_COLORS.lateral, double: true, anchor: p });
      texts.push(`MZ ${U.num(l.mz, "moment", o.decimals, all)}`);
    }
    if (texts.length > (several ? 1 : 0)) scene.labels.push({ position: add(p, [len * 0.25, 0, len * 0.35]), text: texts.join("\n"), className: "lbl-value", anchor: p });
  }
  return { scene, maxValue: max };
}

/**
 * Whether the edge of an element of `area` between joints `a` and `b` was drawn already: elements of one area
 * share their inner edges, and each is drawn once (the same line twice looks the same).
 */
function edgeOnce() {
  const seen = new Set<string>();
  return (area: string, a: string, b: string) => {
    const key = a < b ? `${area}|${a}|${b}` : `${area}|${b}|${a}`;
    if (seen.has(key)) return true;
    seen.add(key);
    return false;
  };
}

/** Corners of an area if it is shown in this view (not hidden, every corner in the view plane). */
function shownArea(m: Model, o: ResultsSceneOptions, id: string, nodes: string[]): Vec3[] | null {
  if (hiddenSet(o.hidden?.areas).has(id)) return null;
  const p = areaCorners(m, nodes);
  return p && p.every((q) => inView(q, o.view)) ? p : null;
}

/** Suffix of the automatic stiff zones the mesh step adds over columns and walls (`<column or wall>~stiff`). */
const STIFF_ZONE = "~stiff";

/**
 * Whether the area object with this id is shown (its mesh elements are drawn with it). An automatic stiff zone
 * is no model area: its elements are shown with its column or wall, where their corners (`nodes`, at `at`) are in view.
 */
function areaShown(m: Model, o: ResultsSceneOptions, id: string, nodes?: string[], at?: Map<string, Vec3>): boolean {
  const a = areaOf(m, id);
  if (a) return !!shownArea(m, o, a.id, a.nodes);
  if (!id.endsWith(STIFF_ZONE) || !nodes || !at) return false;
  const of = id.slice(0, -STIFF_ZONE.length);
  if (hiddenSet(o.hidden?.frames).has(of) || hiddenSet(o.hidden?.areas).has(of)) return false;
  return nodes.every((n) => {
    const q = at.get(n);
    return !!q && inView(q, o.view);
  });
}

/** Mesh edges over contours: thin and see-through, so the colours show (as 1 pixel is the thinnest line). */
const EDGE_OPACITY = 0.35;

function shells(scene: SceneData, m: Model, r: Results, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const comp = o.shellComponent ?? "M11";
  // Elements of the analysis mesh (corners at mesh joints `~1`…) or areas analysed as one element.
  const at = jointPositions(m, r.mesh);
  const stageCtx = stageResultContext(m, r, c, o.stageTable);
  const absent = stageAbsentSets(m, r, c, o.stageTable);
  const list = (c.shells ?? []).filter(
    (s) => !absent?.areas.has(s.area) && areaShown(m, o, s.area, s.nodes, at) && cornersOf(at, s.nodes),
  );
  // Stresses use each element's thickness (the stage's area section, or NaN when thickness changes across stages at Max/Min/combo).
  const thick = new Map<Id, number>();
  const thicknessOf = (s: ShellResult) => {
    const cached = thick.get(s.area);
    if (cached !== undefined) return cached;
    const override = stageCtx.noStressAreas.has(s.area) ? null : stageCtx.areaSections?.get(s.area);
    const val = shellThickness(m, s.area, override);
    thick.set(s.area, val);
    return val;
  };
  const values = shellCornerValues(list, comp, !!o.averaged, thicknessOf);
  // Elements without a thickness (no stresses) are left out of the range.
  for (const [s, v] of values) if (v.some((x) => !Number.isFinite(x))) values.delete(s);
  let min = Infinity;
  let max = -Infinity;
  for (const v of values.values()) for (const x of v) [min, max] = [Math.min(min, x), Math.max(max, x)];
  if (!list.length) [min, max] = [0, 0];
  // The colours span the given range (values beyond it take its end colours), else the values shown.
  const [cmin, cmax] = o.contourRange ? [o.contourRange.min, o.contourRange.max] : [min, max];
  // Value labels at the largest and smallest corner (hover an area for all its corners).
  const extremes: { at: Vec3; v: number }[] = [];
  const drawn = edgeOnce();
  for (const s of list) {
    const p = cornersOf(at, s.nodes)!;
    const v = values.get(s);
    if (!v) continue;
    const pick = { kind: "area" as const, id: s.area };
    scene.meshes.push(contourMesh(p, v, cmin, cmax, pick));
    for (let k = 0; k < p.length; k++) {
      if (!drawn(s.area, s.nodes[k], s.nodes[(k + 1) % p.length])) scene.lines.push({ a: p[k], b: p[(k + 1) % p.length], color: RESULT_COLORS.edge, width: 1, opacity: EDGE_OPACITY, pick });
    }
    // Element corner values sit a little inside their element.
    const mid = centroid(p);
    p.forEach((q, k) => {
      const at = o.averaged ? q : add(q, scale(sub(mid, q), 0.18));
      if (v[k] === max && !extremes.some((e) => e.v === max)) extremes.push({ at, v: v[k] });
      if (v[k] === min && !extremes.some((e) => e.v === min)) extremes.push({ at, v: v[k] });
    });
  }
  const range = Math.max(Math.abs(min), Math.abs(max));
  if (o.showValues) for (const e of extremes) scene.labels.push({ position: e.at, text: modelUnits(m).num(e.v, shellQuantity(comp), o.decimals, range), className: e.v < 0 ? "lbl-value neg" : "lbl-value" });
  return { scene, maxValue: range, legend: { min: cmin, max: cmax } };
}

/**
 * Whose designed bars the cracked view shows: the floors' or the beams' as chosen, the others' when only they
 * have designed bars.
 */
export function crackedBars(r: Results, of: "floors" | "beams" | undefined): "floors" | "beams" {
  if (of === "beams") return r.beam_design?.length ? "beams" : "floors";
  return r.slab_design?.length || !r.beam_design?.length ? "floors" : "beams";
}

/** The cracked view's legend unit: factors, or the designed bars' (floors per unit width, beams as an area). */
export function crackedUnit(r: Results, show: "factors" | "bottom" | "top", of: "floors" | "beams" | undefined, us: boolean): string {
  if (show === "factors") return t("side.factor");
  return crackedBars(r, of) === "beams" ? (us ? "in²" : "mm²") : us ? "in²/ft" : "mm²/m";
}

/**
 * A frame's designed bars (results `beam_design`): the largest top and bottom bars over its beam elements (the
 * frame itself, or the pieces it was analysed as), and the first reason one of them cannot be designed. Null
 * when it has none.
 */
export function beamDesignOf(r: Results, frame: Id): { top: number; bottom: number; failed?: string } | null {
  const pieces = new Set((r.mesh?.frames ?? []).filter((p) => p.parent === frame).map((p) => p.id));
  const own = (r.beam_design ?? []).filter((b) => b.element === frame || pieces.has(b.element));
  if (!own.length) return null;
  const failed = own.find((b) => b.failed)?.failed;
  return { top: Math.max(...own.map((b) => b.top)), bottom: Math.max(...own.map((b) => b.bottom)), ...(failed ? { failed } : {}) };
}

/**
 * A cracked case's bending factors (the last analysis's, per floor element, in local direction 1 or 2) as
 * contours from 0 to 1: one colour per element. Elements without a factor (walls, other cases) are not drawn.
 * With designed bars shown: the floors' per unit width (mm2/m, in2/ft), or the beams' (mm2, in2) as lines
 * coloured from 0 to the largest, beams that cannot be designed grey and left out of the range and label.
 */
function crackedFactors(scene: SceneData, m: Model, r: Results, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const dir = o.crackedDir ?? "m11";
  const show = o.crackedShow ?? "factors";
  const beamBars = show !== "factors" && crackedBars(r, o.crackedOf) === "beams";
  const us = modelUnits(m).system === "US";
  // Designed bars per unit width, shown in mm2/m (in2/ft with US units); beams' bars in mm2 (in2).
  const steelScale = us ? 0.3048 / 0.0254 ** 2 : 1e6;
  const barScale = us ? 1 / 0.0254 ** 2 : 1e6;
  const factor =
    show === "factors"
      ? new Map((c.cracked ?? []).map((f) => [f.element, f[dir]]))
      : beamBars
        ? new Map<Id, number>()
        : new Map((r.slab_design ?? []).map((s) => [s.element, s[show][dir === "m11" ? 0 : 1] * steelScale]));
  const at = jointPositions(m, r.mesh);
  const list = (c.shells ?? []).filter((s) => factor.has(s.element) && areaShown(m, o, s.area, s.nodes, at) && cornersOf(at, s.nodes));
  // Beams: each beam element (a frame or a piece of one) as a line coloured by its factor on I33.
  const pieces = new Map((r.mesh?.frames ?? []).map((p) => [p.id, p]));
  const beamValues: { element: Id; v: number; failed?: boolean }[] =
    show === "factors" ? (c.cracked_beams ?? []).map((b) => ({ element: b.element, v: b.i33 })) : beamBars ? (r.beam_design ?? []).map((b) => ({ element: b.element, v: b[show] * barScale, failed: !!b.failed })) : [];
  const beams = beamValues.flatMap((b) => {
    const piece = pieces.get(b.element);
    const f = piece ? undefined : frameOf(m, b.element);
    const object = piece ? frameOf(m, piece.parent) : f;
    const nodes = piece ? piece.nodes : f?.nodes;
    const p = nodes ? cornersOf(at, nodes) : null;
    return object && p && p.length === 2 && !hiddenSet(o.hidden?.frames).has(object.id) && p.every((q) => inView(q, o.view)) ? [{ id: object.id, p, v: b.v, failed: b.failed }] : [];
  });
  let [min, max] = [Infinity, -Infinity];
  for (const s of list) [min, max] = [Math.min(min, factor.get(s.element)!), Math.max(max, factor.get(s.element)!)];
  for (const b of beams) if (!b.failed) [min, max] = [Math.min(min, b.v), Math.max(max, b.v)];
  if (!list.length && !beams.length) return { scene, maxValue: 0 };
  if (min > max) [min, max] = [0, 0];
  const [cmin, cmax] = o.contourRange ? [o.contourRange.min, o.contourRange.max] : show === "factors" ? [0, 1] : [Math.min(0, min), max];
  const drawn = edgeOnce();
  let low: { at: Vec3; v: number } | null = null;
  for (const s of list) {
    const p = cornersOf(at, s.nodes)!;
    const v = factor.get(s.element)!;
    const pick = { kind: "area" as const, id: s.area };
    scene.meshes.push(contourMesh(p, p.map(() => v), cmin, cmax, pick));
    for (let k = 0; k < p.length; k++) {
      if (!drawn(s.area, s.nodes[k], s.nodes[(k + 1) % p.length])) scene.lines.push({ a: p[k], b: p[(k + 1) % p.length], color: RESULT_COLORS.edge, width: 1, opacity: EDGE_OPACITY, pick });
    }
    if (!low || (show === "factors" ? v < low.v : v > low.v)) low = { at: centroid(p), v };
  }
  for (const b of beams) {
    if (b.failed) {
      scene.lines.push({ a: b.p[0], b: b.p[1], color: RESULT_COLORS.failed, width: 5, pick: { kind: "frame", id: b.id } });
      continue;
    }
    const tt = cmax > cmin ? Math.min(1, Math.max(0, (b.v - cmin) / (cmax - cmin))) : 0;
    const [rr, gg, bb] = rampColor(tt);
    const color = "#" + [rr, gg, bb].map((x) => Math.round(x * 255).toString(16).padStart(2, "0")).join("");
    scene.lines.push({ a: b.p[0], b: b.p[1], color, width: 5, pick: { kind: "frame", id: b.id } });
    if (!low || (show === "factors" ? b.v < low.v : b.v > low.v)) low = { at: centroid(b.p), v: b.v };
  }
  if (o.showValues && low) scene.labels.push({ position: low.at, text: show === "factors" ? fmt(low.v, 0, 3) : fmt(low.v, 0, 4), className: "lbl-value" });
  return { scene, maxValue: max, legend: { min: cmin, max: cmax } };
}

/**
 * Whether a case's deformed shape can be animated: one shape (not an envelope's maximum or minimum, which are
 * values of different cases at each point, nor a response spectrum case's sizes, which have no sign).
 */
export const swingable = (c: CaseResult | undefined) => !!c && !c.spectrum && c.step !== "max" && c.step !== "min";

/** Whether `caseId` (possibly with a `|step` suffix) refers to a load case with large-displacement geometry. */
export function isLargeDisplacementCase(m: Model, caseId: string | null | undefined): boolean {
  if (!caseId) return false;
  const base = caseId.split("|")[0];
  return m.load_cases.find((lc) => lc.id === base)?.nonlinear?.geometry === "large";
}

function deformed(scene: SceneData, m: Model, r: Results, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  let max = 0;
  for (const d of c.displacements) max = Math.max(max, Math.hypot(d.ux, d.uy, d.uz));
  const members = resultMembers(c);
  for (const { er } of members) for (const s of er.stations) max = Math.max(max, Math.hypot(s.ux, s.uy, s.uz));
  const large = isLargeDisplacementCase(m, c.id);
  const k = max > 0 ? (large ? 1 : (0.08 * o.size) / max) * o.scale : 0;
  const at = jointPositions(m, r.mesh);
  const disp = new Map(c.displacements.map((d) => [d.node, d]));
  const useCubic = !!o.cubic && !large;
  const pieces = useCubic ? framePieces(r) : null;
  const swing = o.animate === true;
  for (const { er, kind } of members) {
    if (!elementInView(m, er, o, kind)) continue;
    // Cubic curve: a frame (not a truss, not a link: no bending to show) through its pieces' ends.
    const frame = kind === "frame" ? frameOf(m, er.element) : undefined;
    const curve = pieces && frame && frame.type !== "truss" ? curveLines(m, frame, pieces.get(er.element) ?? [er.nodes], at, disp, k) : null;
    // Each point carries its displacement drawn (`motion`): the animation swings the shape.
    if (curve) {
      for (const l of curve) scene.lines.push({ a: l.a, b: l.b, color: RESULT_COLORS.deformed, width: 2.5, pick: { kind, id: er.element }, ...(swing ? { motion: [l.da, l.db] as [Vec3, Vec3] } : {}) });
      continue;
    }
    const color = kind === "link" ? RESULT_COLORS.link : RESULT_COLORS.deformed;
    let prev: { p: Vec3; d: Vec3 } | null = null;
    for (const s of er.stations) {
      const p0 = stationPoint(m, er, s.x);
      if (!p0) break;
      const d = scale([s.ux, s.uy, s.uz], k);
      const p = add(p0, d);
      if (prev) scene.lines.push({ a: prev.p, b: p, color, width: kind === "link" ? 4 : 2.5, pick: { kind, id: er.element }, ...(swing ? { motion: [prev.d, d] as [Vec3, Vec3] } : {}) });
      prev = { p, d };
    }
  }
  // A step made from the modes (the time slider's: its joint displacements only): frames drawn between their
  // joints, straight through their analysis pieces' joints or as cubic curves.
  if (!members.length && c.transient) {
    const hidden = hiddenSet(o.hidden?.frames);
    const all = pieces ?? framePieces(r);
    const dOf = (n: Id): Vec3 | null => {
      const d = disp.get(n);
      return d ? scale([d.ux, d.uy, d.uz], k) : null;
    };
    for (const e of m.frames) {
      if (hidden.has(e.id)) continue;
      const [a, b] = [nodeOf(m, e.nodes[0]), nodeOf(m, e.nodes[1])];
      if (!a || !b || !inView(pos(a), o.view) || !inView(pos(b), o.view)) continue;
      const parts = all.get(e.id) ?? [e.nodes];
      const pick = { kind: "frame" as const, id: e.id };
      const curve = useCubic && e.type !== "truss" ? curveLines(m, e, parts, at, disp, k) : null;
      if (curve) {
        for (const l of curve) scene.lines.push({ a: l.a, b: l.b, color: RESULT_COLORS.deformed, width: 2.5, pick, ...(swing ? { motion: [l.da, l.db] as [Vec3, Vec3] } : {}) });
        continue;
      }
      for (const [i, j] of parts) {
        const [p, q, di, dj] = [at.get(i), at.get(j), dOf(i), dOf(j)];
        if (p && q && di && dj) scene.lines.push({ a: add(p, di), b: add(q, dj), color: RESULT_COLORS.deformed, width: 2.5, pick, ...(swing ? { motion: [di, dj] as [Vec3, Vec3] } : {}) });
      }
    }
  }
  // Areas: their mesh elements when the model was meshed, else each area as its one element.
  const motionOf = (nodes: string[]): Vec3[] | undefined => !swing ? undefined : nodes.map((n) => {
    const d = disp.get(n)!;
    return scale([d.ux, d.uy, d.uz], k);
  });
  const moved = (nodes: string[]): Vec3[] | null => {
    const p = cornersOf(at, nodes);
    if (!p) return null;
    const out: Vec3[] = [];
    for (let i = 0; i < nodes.length; i++) {
      const d = disp.get(nodes[i]);
      if (!d) return null;
      out.push(add(p[i], scale([d.ux, d.uy, d.uz], k)));
    }
    return out;
  };
  const elements = r.mesh?.shells ?? [];
  const meshed = new Set(elements.map((el) => el.parent));
  const faces = [
    ...elements.map((el) => ({ area: el.parent, nodes: el.nodes })),
    ...m.areas.filter((a) => !meshed.has(a.id) && a.section && !a.opening).map((a) => ({ area: a.id, nodes: a.nodes })),
  ];
  const drawn = edgeOnce();
  // Contours: the chosen displacement at each corner, the colours over the given range or the values shown.
  const contour = o.deformedContour && o.deformedContour !== "none" ? o.deformedContour : null;
  let legend: { min: number; max: number } | undefined;
  if (contour) {
    let [lo, hi] = [Infinity, -Infinity];
    for (const f of faces) {
      if (!areaShown(m, o, f.area, f.nodes, at)) continue;
      for (const n of f.nodes) {
        const d = disp.get(n);
        if (d) [lo, hi] = [Math.min(lo, contourValue(d, contour)), Math.max(hi, contourValue(d, contour))];
      }
    }
    // Swinging (Animate): the range of the whole swing, symmetric about 0 (0 up for the size), so the colours can
    // follow it; else the values shown.
    if (lo <= hi) legend = o.contourRange ? { ...o.contourRange } : swing ? swingRange([lo, hi], contour) : { min: lo, max: hi };
  }
  for (const f of faces) {
    if (!areaShown(m, o, f.area, f.nodes, at)) continue;
    const p = moved(f.nodes);
    const skip = (k: number) => drawn(f.area, f.nodes[k], f.nodes[(k + 1) % f.nodes.length]);
    if (!p) continue;
    if (legend && contour) {
      const v = f.nodes.map((n) => contourValue(disp.get(n)!, contour));
      const mo = motionOf(f.nodes);
      scene.meshes.push(contourMesh(p, v, legend.min, legend.max, { kind: "area", id: f.area }, mo));
      for (let i = 0; i < p.length; i++) if (!skip(i)) scene.lines.push({ a: p[i], b: p[(i + 1) % p.length], color: RESULT_COLORS.edge, width: 1, opacity: EDGE_OPACITY, pick: { kind: "area", id: f.area }, ...(mo ? { motion: [mo[i], mo[(i + 1) % p.length]] as [Vec3, Vec3] } : {}) });
    } else addAreaFace(scene, p, RESULT_COLORS.deformed, 0.18, RESULT_COLORS.deformed, elements.length ? 1 : 1.5, false, { kind: "area", id: f.area }, motionOf(f.nodes), skip);
  }
  for (const d of c.displacements) {
    const n = nodeOf(m, d.node);
    if (!n || !nodeShown(d.node, pos(n), o)) continue;
    const mo = scale([d.ux, d.uy, d.uz], k);
    scene.points.push({ position: add(pos(n), mo), color: RESULT_COLORS.deformed, size: 6, pick: { kind: "node", id: d.node }, ...(swing ? { motion: mo } : {}) });
  }
  // Every joint shown (mesh joints too) where the deformed shape draws it: hovering snaps to them.
  const joints: { id: string; at: Vec3; p: Vec3; d: Disp }[] = [];
  for (const d of c.displacements) {
    const p0 = at.get(d.node);
    if (!p0 || !nodeShown(d.node, p0, o)) continue;
    joints.push({ id: d.node, at: add(p0, scale([d.ux, d.uy, d.uz], k)), p: p0, d });
  }
  return { scene, maxValue: max, joints, ...(legend ? { legend } : {}), ...(legend && contour && swing ? { contourSwing: swingContour(legend, contour) } : {}) };
}

/** The analysis pieces of each meshed frame (their end joints), by frame; a frame not meshed is not listed. */
function framePieces(r: Results): Map<string, string[][]> {
  const pieces = new Map<string, string[][]>();
  for (const el of r.mesh?.frames ?? []) {
    const list = pieces.get(el.parent);
    if (list) list.push(el.nodes);
    else pieces.set(el.parent, [el.nodes]);
  }
  return pieces;
}

/**
 * The segments of cubic curves through a frame's pieces (`cubicPoints`), each end with its displacement (the
 * animation's motion); null when a piece's joint or its displacement is not known (the frame is then drawn straight).
 */
function curveLines(m: Model, frame: Frame, pieces: string[][], at: Map<Id, Vec3>, disp: { get(id: Id): Disp | undefined }, k: number): { a: Vec3; b: Vec3; da: Vec3; db: Vec3 }[] | null {
  const out: { a: Vec3; b: Vec3; da: Vec3; db: Vec3 }[] = [];
  // The frame's bending releases act at its own two ends (the pieces the mesh step makes keep them only there).
  const [n0, n1] = [nodeOf(m, frame.nodes[0]), nodeOf(m, frame.nodes[1])];
  const axes = n0 && n1 ? localAxes(pos(n0), pos(n1), frame.angle ?? 0) : null;
  const bending = (end: "i" | "j") => (frame.releases?.[end] ?? []).filter((x): x is "M2" | "M3" => x === "M2" || x === "M3");
  const releasedAt = (node: Id) => (node === frame.nodes[0] ? bending("i") : node === frame.nodes[1] ? bending("j") : []);
  for (const [i, j] of pieces) {
    const [pa, pb, da, db] = [at.get(i), at.get(j), disp.get(i), disp.get(j)];
    if (!pa || !pb || !da || !db) return null;
    const [ri, rj] = [releasedAt(i), releasedAt(j)];
    const released = axes && (ri.length || rj.length) ? { axes: [axes[1], axes[2]] as [Vec3, Vec3], i: ri, j: rj } : undefined;
    const pts = cubicPoints(pa, pb, da, db, k, CUBIC_SEGMENTS, released);
    for (let s = 1; s < pts.length; s++) out.push({ a: pts[s - 1].p, b: pts[s].p, da: pts[s - 1].d, db: pts[s].d });
  }
  return out;
}

const ZERO: Disp = { ux: 0, uy: 0, uz: 0, rx: 0, ry: 0, rz: 0 };

/**
 * A step's contour colours: each face's corners' places on the colour range (`contourMesh`'s ramp positions, the
 * same four on every vertex of the face), from the step's values `u` (six per joint).
 */
export function recolour(u: ArrayLike<number>, c: Exclude<DeformedContour, "none">, range: { min: number; max: number }, faces: { ramp: number[]; corners: number[]; triangle: boolean }[]) {
  const span = range.max - range.min;
  const t = [0, 0, 0, 0];
  for (const f of faces) {
    for (let i = 0; i < f.corners.length; i++) t[i] = span > 0 ? (stepContourValue(u, f.corners[i], c) - range.min) / span : 0.5;
    if (f.triangle) t[3] = t[2];
    const r = f.ramp;
    for (let o = 0; o < r.length; o += 4) {
      r[o] = t[0];
      r[o + 1] = t[1];
      r[o + 2] = t[2];
      r[o + 3] = t[3];
    }
  }
}

/**
 * A history case played (Display > Deformed, Animate): its shape drawn from joint values (frames and their mesh
 * pieces as straight lines or cubic curves, links, areas as their elements, joints), every point at rest with its
 * displacement as `motion` (the view draws position plus motion). `play` puts a step's values into the items'
 * motion and the view copies it into what it draws (`Viewport.refreshMotion`): playing builds nothing again.
 * Every step at one scale, the history's peak's. Area contours: each step's values recolour the faces (their
 * corners' ramp positions, copied with the motion), on one range for the whole case (the user's, else the case's
 * Max and Min of that contour), so colours compare between steps and the legend stays.
 */
function historyScene(scene: SceneData, m: Model, r: Results, o: ResultsSceneOptions, h: NonNullable<ResultsSceneOptions["history"]>): ResultsScene {
  scene.live = true;
  const k = historyScale(o.size, h.peak, o.scale);
  const index = new Map(h.joints.map((id, i) => [id, i]));
  const at = jointPositions(m, r.mesh);
  // Each point moved: the array its motion is in, where, and its joint.
  const arrays: number[][] = [];
  const offsets: number[] = [];
  const joints: number[] = [];
  const target = (a: number[], off: number, j: number) => {
    arrays.push(a);
    offsets.push(off);
    joints.push(j);
  };
  const rest = (id: Id): Vec3 | null => (index.has(id) ? (at.get(id) ?? null) : null);
  const straight = (a: Id, b: Id, color: string, width: number, pick: PickRef) => {
    const [p, q] = [rest(a), rest(b)];
    if (!p || !q) return;
    const motion: [Vec3, Vec3] = [[0, 0, 0], [0, 0, 0]];
    scene.lines.push({ a: p, b: q, color, width, pick, motion });
    target(motion[0], 0, index.get(a)!);
    target(motion[1], 0, index.get(b)!);
  };
  // Cubic curves: their points worked out again each step (they depend on the ends' rotations too).
  const curves: { frame: Frame; pieces: string[][]; items: SceneLine[] }[] = [];
  const atRest = { get: (id: Id) => (index.has(id) ? ZERO : undefined) };
  const pieces = framePieces(r);
  for (const e of m.frames) {
    if (hiddenSet(o.hidden?.frames).has(e.id)) continue;
    const [a, b] = [nodeOf(m, e.nodes[0]), nodeOf(m, e.nodes[1])];
    if (!a || !b || !inView(pos(a), o.view) || !inView(pos(b), o.view)) continue;
    const parts = pieces.get(e.id) ?? [e.nodes];
    const pick = { kind: "frame" as const, id: e.id };
    const curve = o.cubic && e.type !== "truss" ? curveLines(m, e, parts, at, atRest, k) : null;
    if (curve) {
      const items = curve.map((l): SceneLine => ({ a: l.a, b: l.b, color: RESULT_COLORS.deformed, width: 2.5, pick, motion: [l.da, l.db] }));
      scene.lines.push(...items);
      curves.push({ frame: e, pieces: parts, items });
      continue;
    }
    for (const [i, j] of parts) straight(i, j, RESULT_COLORS.deformed, 2.5, pick);
  }
  for (const l of m.links ?? []) {
    if (hiddenSet(o.hidden?.links).has(l.id)) continue;
    const [a, b] = [nodeOf(m, l.nodes[0]), nodeOf(m, l.nodes[1])];
    if (!a || !b || !inView(pos(a), o.view) || !inView(pos(b), o.view)) continue;
    straight(l.nodes[0], l.nodes[1], RESULT_COLORS.link, 4, { kind: "link", id: l.id });
  }
  // Areas: their mesh elements when the model was meshed, else each area as its one element.
  const elements = r.mesh?.shells ?? [];
  const meshed = new Set(elements.map((el) => el.parent));
  const faces = [
    ...elements.map((el) => ({ area: el.parent, nodes: el.nodes })),
    ...m.areas.filter((a) => !meshed.has(a.id) && a.section && !a.opening).map((a) => ({ area: a.id, nodes: a.nodes })),
  ];
  const drawn = edgeOnce();
  const contour = o.deformedContour && o.deformedContour !== "none" ? o.deformedContour : null;
  const legend = contour ? (o.contourRange ? { ...o.contourRange } : (h.ranges?.[contour] ?? null)) : null;
  // Contour faces: each one's ramp positions (four per vertex) and its corners' joints, recoloured each step.
  const ramps: { ramp: number[]; corners: number[]; triangle: boolean }[] = [];
  for (const f of faces) {
    if (!areaShown(m, o, f.area, f.nodes, at)) continue;
    const p = f.nodes.map(rest);
    if (!p.every((x) => x)) continue;
    if (contour && legend) {
      const pick = { kind: "area" as const, id: f.area };
      const corners = f.nodes.map((n) => index.get(n)!);
      // Each corner's motion holds its joint's number until the mesh is made, then is set from the step.
      const mesh = contourMesh(p as Vec3[], corners.map(() => 0), legend.min, legend.max, pick, corners.map((j) => [j, 0, 0]));
      scene.meshes.push(mesh);
      const mo = mesh.motion!;
      for (let v = 0; v < mo.length; v += 3) target(mo, v, mo[v]);
      ramps.push({ ramp: mesh.contour!.ramp, corners, triangle: mesh.contour!.triangle });
      for (let i = 0; i < corners.length; i++) {
        const j = (i + 1) % corners.length;
        if (drawn(f.area, f.nodes[i], f.nodes[j])) continue;
        const motion: [Vec3, Vec3] = [[0, 0, 0], [0, 0, 0]];
        scene.lines.push({ a: p[i]!, b: p[j]!, color: RESULT_COLORS.edge, width: 1, opacity: EDGE_OPACITY, pick, motion });
        target(motion[0], 0, corners[i]);
        target(motion[1], 0, corners[j]);
      }
      continue;
    }
    const [mesh0, line0] = [scene.meshes.length, scene.lines.length];
    // Each corner's motion holds its joint's number until the items are made, then is set from the step.
    addAreaFace(scene, p as Vec3[], RESULT_COLORS.deformed, 0.18, RESULT_COLORS.deformed, elements.length ? 1 : 1.5, false, { kind: "area", id: f.area }, f.nodes.map((n) => [index.get(n)!, 0, 0]), (i) => drawn(f.area, f.nodes[i], f.nodes[(i + 1) % f.nodes.length]));
    for (const mesh of scene.meshes.slice(mesh0)) {
      const mo = mesh.motion!;
      for (let v = 0; v < mo.length; v += 3) target(mo, v, mo[v]);
    }
    for (const line of scene.lines.slice(line0)) {
      const [ma, mb] = line.motion!;
      line.motion = [[0, 0, 0], [0, 0, 0]];
      target(line.motion[0], 0, ma[0]);
      target(line.motion[1], 0, mb[0]);
    }
  }
  for (const id of h.joints) {
    const n = nodeOf(m, id);
    if (!n || !nodeShown(id, pos(n), o)) continue;
    const motion: Vec3 = [0, 0, 0];
    scene.points.push({ position: pos(n), color: RESULT_COLORS.deformed, size: 6, pick: { kind: "node", id }, motion });
    target(motion, 0, index.get(id)!);
  }
  const play = (u: Float32Array) => {
    for (let t = 0; t < arrays.length; t++) {
      const [a, off, j] = [arrays[t], offsets[t], 6 * joints[t]];
      a[off] = k * u[j];
      a[off + 1] = k * u[j + 1];
      a[off + 2] = k * u[j + 2];
    }
    const disp = {
      get: (id: Id): Disp | undefined => {
        const i = index.get(id);
        if (i === undefined) return undefined;
        const j = 6 * i;
        return { ux: u[j], uy: u[j + 1], uz: u[j + 2], rx: u[j + 3], ry: u[j + 4], rz: u[j + 5] };
      },
    };
    for (const c of curves) {
      const lines = curveLines(m, c.frame, c.pieces, at, disp, k);
      lines?.forEach((l, s) => {
        if (c.items[s]) c.items[s].motion = [l.da, l.db];
      });
    }
    if (contour && legend) recolour(u, contour, legend, ramps);
  };
  play(h.first);
  return { scene, maxValue: h.peak, play, ...(legend ? { legend } : {}) };
}

/**
 * Display > Mode Shape: mode `o.modeNumber` of the modal case, drawn from its joint displacements (frames
 * and their mesh pieces as straight lines, areas as their elements). Every point carries its displacement as
 * `motion`, so a view can swing the drawn shape for the animation without building it again.
 */
function modeShape(scene: SceneData, m: Model, r: Results, o: ResultsSceneOptions): ResultsScene {
  const modal = modalResultsFor(r, o.modeCase ?? null);
  const mode = modal?.modes.find((x) => x.mode === (o.modeNumber ?? 1)) ?? modal?.modes[0];
  return shapeScene(scene, m, r, o, mode?.shape);
}

/** The buckling case and mode a view shows: the case named (else the first) and its mode (else its first). */
export function bucklingOf(r: Pick<Results, "buckling">, id: Id | null | undefined, n: number | undefined) {
  const all = r.buckling ?? [];
  const c = all.find((x) => x.id === id) ?? all[0];
  return c && (c.modes.find((x) => x.mode === (n ?? 1)) ?? c.modes[0]);
}

/** Display > Buckled Shape: a buckling mode's shape, drawn as a mode's. */
function bucklingShape(scene: SceneData, m: Model, r: Results, o: ResultsSceneOptions): ResultsScene {
  return shapeScene(scene, m, r, o, bucklingOf(r, o.bucklingCase, o.bucklingMode)?.shape);
}

/** A shape (a mode's or a buckled one) over the model, at a tenth of its size times the scale, swinging when animated. */
function shapeScene(scene: SceneData, m: Model, r: Results, o: ResultsSceneOptions, shape: ModeShape | undefined): ResultsScene {
  const mode = shape ? { shape } : undefined;
  if (!mode?.shape?.length) return { scene, maxValue: 0 };
  const out = filteredOut(m, o.hiddenTypes);
  let max = 0;
  for (const d of mode.shape) max = Math.max(max, Math.hypot(d.ux, d.uy, d.uz));
  const k = max > 0 ? ((0.1 * o.size) / max) * o.scale : 0;
  const at = jointPositions(m, r.mesh);
  const disp = new Map(mode.shape.map((d) => [d.node, d]));
  // Each point's displacement at full size (the animation swings it) and where it is drawn then.
  const motion = (n: string): Vec3 => {
    const d = disp.get(n)!;
    return scale([d.ux, d.uy, d.uz], k);
  };
  const moved = (n: string): Vec3 | null => {
    const p = at.get(n);
    return p && disp.has(n) ? add(p, motion(n)) : null;
  };
  const hidden = new Set([...(o.hidden?.frames ?? []), ...out.frames]);
  const pieces = framePieces(r);
  for (const e of m.frames) {
    if (hidden.has(e.id)) continue;
    const [a, b] = [nodeOf(m, e.nodes[0]), nodeOf(m, e.nodes[1])];
    if (!a || !b || !inView(pos(a), o.view) || !inView(pos(b), o.view)) continue;
    // Cubic curve (not a truss: no bending), each point swinging with its own displacement.
    const curve = o.cubic && e.type !== "truss" ? curveLines(m, e, pieces.get(e.id) ?? [e.nodes], at, disp, k) : null;
    if (curve) {
      for (const l of curve) scene.lines.push({ a: l.a, b: l.b, color: RESULT_COLORS.deformed, width: 2.5, pick: { kind: "frame", id: e.id }, motion: [l.da, l.db] });
      continue;
    }
    for (const [i, j] of pieces.get(e.id) ?? [e.nodes]) {
      const [p, q] = [moved(i), moved(j)];
      if (p && q) scene.lines.push({ a: p, b: q, color: RESULT_COLORS.deformed, width: 2.5, pick: { kind: "frame", id: e.id }, motion: [motion(i), motion(j)] });
    }
  }
  const elements = r.mesh?.shells ?? [];
  const meshed = new Set(elements.map((el) => el.parent));
  const faces = [
    ...elements.map((el) => ({ area: el.parent, nodes: el.nodes })),
    ...m.areas.filter((a) => !meshed.has(a.id) && a.section && !a.opening).map((a) => ({ area: a.id, nodes: a.nodes })),
  ];
  const oh: ResultsSceneOptions = { ...o, hidden: { ...o.hidden, areas: [...(o.hidden?.areas ?? []), ...out.areas] } };
  const drawn = edgeOnce();
  // Area contours: the shape's own values (its normalisation, not lengths) on a range symmetric about 0 (0 up for
  // the size), the user's when set; the colours follow the swing in the view (`contourSwing`).
  const contour = o.deformedContour && o.deformedContour !== "none" ? o.deformedContour : null;
  const shown = faces.filter((f) => areaShown(m, oh, f.area, f.nodes, at) && f.nodes.every((n) => moved(n)));
  const legend = contour ? (o.contourRange ? { ...o.contourRange } : swingRange(shown.flatMap((f) => f.nodes.map((n) => contourValue(disp.get(n)!, contour))), contour)) : undefined;
  for (const f of shown) {
    const p = f.nodes.map(moved) as Vec3[];
    const skip = (k: number) => drawn(f.area, f.nodes[k], f.nodes[(k + 1) % f.nodes.length]);
    const mo = f.nodes.map(motion);
    if (!contour || !legend) {
      addAreaFace(scene, p, RESULT_COLORS.deformed, 0.18, RESULT_COLORS.deformed, 1, false, { kind: "area", id: f.area }, mo, skip);
      continue;
    }
    const pick = { kind: "area" as const, id: f.area };
    scene.meshes.push(contourMesh(p, f.nodes.map((n) => contourValue(disp.get(n)!, contour)), legend.min, legend.max, pick, mo));
    for (let i = 0; i < p.length; i++) if (!skip(i)) scene.lines.push({ a: p[i], b: p[(i + 1) % p.length], color: RESULT_COLORS.edge, width: 1, opacity: EDGE_OPACITY, pick, motion: [mo[i], mo[(i + 1) % p.length]] });
  }
  for (const d of mode.shape) {
    const n = nodeOf(m, d.node);
    if (!n || !nodeShown(d.node, pos(n), o)) continue;
    scene.points.push({ position: moved(d.node)!, color: RESULT_COLORS.deformed, size: 6, pick: { kind: "node", id: d.node }, motion: motion(d.node) });
  }
  return { scene, maxValue: max, ...(contour && legend ? { legend, contourSwing: swingContour(legend, contour) } : {}) };
}

/**
 * The direction a diagram is drawn along: the member's local axis, except in a plan view where that axis is
 * (nearly) vertical: then turned into the plan, at right angles to the member (up becomes its left side seen
 * from above), so the diagram is seen instead of edge-on.
 */
function inPlan(axis: Vec3, along: Vec3, view: ViewSpec): Vec3 {
  if (view.kind !== "plan" || Math.abs(axis[2]) < 0.9) return axis;
  const h: Vec3 = [-along[1], along[0], 0];
  const n = Math.hypot(h[0], h[1]);
  if (n < 1e-9) return axis;
  return scale(h, Math.sign(axis[2]) / n);
}

function forces(scene: SceneData, m: Model, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const comp = o.component;
  const absent = stageAbsentSets(m, null, c, o.stageTable);
  let max = 0;
  const members = resultMembers(c).filter(({ er, kind }) =>
    !absent || !(kind === "link" ? absent.links.has(er.element) : absent.frames.has(er.element)),
  );
  for (const { er } of members) for (const s of er.stations) max = Math.max(max, Math.abs(s[comp]));
  const k = max > 0 ? ((0.1 * o.size) / max) * o.scale : 0;
  const axisIndex = diagramAxis(comp);
  const sign = diagramSign(comp, o.tensionSide);
  const stations: DiagramStation[] = [];
  for (const { er, kind } of members) {
    if (!elementInView(m, er, o, kind)) continue;
    const pick = { kind, id: er.element };
    const dir = scale(inPlan(er.axes[axisIndex], er.axes[0], o.view), sign * k);
    const base = (x: number) => stationPoint(m, er, x)!;
    const tip = (x: number, v: number) => add(base(x), scale(dir, v));
    const st = er.stations;
    // Hovering: each station snaps at its tip, halfway along and on the member.
    for (const s of st) {
      const v = s[comp];
      for (const f of [1, 0.5, 0]) stations.push({ at: tip(s.x, v * f), kind, id: er.element, x: s.x, component: comp, v });
    }
    const pos_: number[] = [];
    const neg: number[] = [];
    const tri = (out: number[], a: Vec3, b: Vec3, cc: Vec3) => out.push(...a, ...b, ...cc);
    for (let i = 0; i + 1 < st.length; i++) {
      const [s0, s1] = [st[i], st[i + 1]];
      const [v0, v1] = [s0[comp], s1[comp]];
      if (s1.x - s0.x <= 0) {
        // A jump at a point load: close the diagram with a straight edge.
        scene.lines.push({ a: tip(s0.x, v0), b: tip(s1.x, v1), color: RESULT_COLORS.outline, width: 1.5, pick });
        continue;
      }
      scene.lines.push({ a: tip(s0.x, v0), b: tip(s1.x, v1), color: RESULT_COLORS.outline, width: 1.5, pick });
      if (v0 * v1 < 0) {
        // Split where the diagram crosses zero so each part gets its sign's colour.
        const xz = s0.x + ((s1.x - s0.x) * v0) / (v0 - v1);
        tri(v0 > 0 ? pos_ : neg, base(s0.x), tip(s0.x, v0), base(xz));
        tri(v1 > 0 ? pos_ : neg, base(xz), tip(s1.x, v1), base(s1.x));
      } else {
        const out = v0 + v1 >= 0 ? pos_ : neg;
        tri(out, base(s0.x), tip(s0.x, v0), tip(s1.x, v1));
        tri(out, base(s0.x), tip(s1.x, v1), base(s1.x));
      }
    }
    // Closing edges at the ends.
    scene.lines.push({ a: base(0), b: tip(0, st[0][comp]), color: RESULT_COLORS.outline, width: 1 });
    const last = st[st.length - 1];
    scene.lines.push({ a: base(last.x), b: tip(last.x, last[comp]), color: RESULT_COLORS.outline, width: 1 });
    if (pos_.length) scene.meshes.push({ positions: pos_, color: RESULT_COLORS.positive, opacity: 0.55 });
    if (neg.length) scene.meshes.push({ positions: neg, color: RESULT_COLORS.negative, opacity: 0.55 });
    if (o.showValues) {
      for (const s of diagramLabelStations(er, comp)) {
        scene.labels.push({
          position: tip(s.x, s[comp]),
          text: modelUnits(m).num(s[comp], frameQuantity(comp), o.decimals, max),
          className: s[comp] < 0 ? "lbl-value neg" : "lbl-value",
        });
      }
    }
  }
  return { scene, maxValue: max, stations };
}

/** Stations worth a value label: both ends, and the largest interior value when it is a peak. */
export function diagramLabelStations(er: ElementResult, comp: Component) {
  const st = er.stations;
  if (st.length === 0) return [];
  const out = [st[0], st[st.length - 1]];
  let peak = st[0];
  for (const s of st) if (Math.abs(s[comp]) > Math.abs(peak[comp])) peak = s;
  const ends = Math.max(Math.abs(st[0][comp]), Math.abs(st[st.length - 1][comp]));
  const interior = peak.x > 0.02 * er.length && peak.x < 0.98 * er.length;
  if (interior && Math.abs(peak[comp]) > ends * (1 + 1e-6)) out.push(peak);
  return out;
}

function reactions(scene: SceneData, m: Model, c: CaseResult, o: ResultsSceneOptions): ResultsScene {
  const absent = stageAbsentSets(m, null, c, o.stageTable);
  let max = 0;
  for (const r of c.reactions) {
    if (absent?.nodes.has(r.node)) continue;
    max = Math.max(max, Math.abs(r.fx), Math.abs(r.fy), Math.abs(r.fz));
  }
  // Drawn at a fixed size on screen: lengths in arrow lengths from the joint, which the view scales to its zoom.
  const len = 1;
  const names = ["FX", "FY", "FZ", "MX", "MY", "MZ"] as const;
  for (const r of c.reactions) {
    if (absent?.nodes.has(r.node)) continue;
    const n = nodeOf(m, r.node);
    if (!n || !nodeShown(r.node, pos(n), o)) continue;
    const p = pos(n);
    const values = [r.fx, r.fy, r.fz, r.mx, r.my, r.mz];
    const all = Math.max(...values.map(Math.abs));
    const texts: string[] = [];
    values.forEach((v, k) => {
      if (Math.abs(v) <= 1e-9 * all || v === 0) return;
      if (o.reactionComponents && !o.reactionComponents.includes(names[k])) return;
      const d: Vec3 = [0, 0, 0];
      d[k % 3] = Math.sign(v);
      if (k < 3) scene.arrows.push({ tail: add(p, scale(d, -len)), head: p, color: RESULT_COLORS.reaction, anchor: p });
      else scene.arrows.push({ tail: p, head: add(p, scale(d, len * 0.8)), color: RESULT_COLORS.reaction, double: true, anchor: p });
      texts.push(`${names[k]} ${modelUnits(m).num(v, k < 3 ? "force" : "moment", o.decimals, all)}`);
    });
    if (texts.length) scene.labels.push({ position: add(p, [len * 0.25, 0, -len * 0.45]), text: texts.join("\n"), className: "lbl-value", anchor: p });
  }
  return { scene, maxValue: max };
}
