// The frame diagram window (right-click a frame on the member force diagram): one frame's equivalent loads, shear,
// moment and deflection for a load case, combination or mode, in the plane of a component, each with its value box:
// the largest and least with their places (Show Max), or the values at a location cursor drawn through every diagram
// (Scroll for Values: dragged or typed). Values are straight between output stations; the deflection is measured
// absolutely or from the frame's minimum, its ends or its story's minimum.

import { useEffect, useId, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";

import { loadCase, loadMode } from "../../actions";
import { t, type Key } from "../../i18n";
import { modalResultsFor } from "../../model/caseSet";
import { clampLocation, equivalentLoads, extremes, PLANES, relativeDeflection, valueAt, type DeflectionReference, type DiagramPlane } from "../../model/frameDiagram";
import { dot, localAxes, pos } from "../../model/geometry";
import { frameType } from "../../model/objectTypes";
import { stageStepLabel } from "../../scene/stageLabels";
import { objectStories, objectsInStory } from "../../model/stories";
import type { CaseResult, Disp, Id, Model, Results, Vec3 } from "../../model/types";
import { caseOf, resultKey } from "../../scene/buildResultsScene";
import { jointPositions } from "../../scene/mesh";
import { useStore } from "../../state/store";
import { frameQuantity } from "../../units/format";
import type { Quantity } from "../../units/units";
import { useUnits } from "../../units/useUnits";
import { Dialog, useWindowItem } from "../Dialog";
import { stepsOf } from "../ResultCasePicker";
import { useStepTable } from "../stepTables";

type Kind = "case" | "combo" | "modal";
const W = 560;
const H = 120;
const PAD = 14;

/** Along the frame: output stations' places, values and joint displacements (a mode's: its joints, no forces). */
interface Along {
  xs: number[];
  shear: number[] | null;
  moment: number[] | null;
  disp: Disp[];
  axes: [Vec3, Vec3, Vec3];
  joints: [Id, Id];
  envelope: boolean;
  /** Joint displacements of the case or mode, for the story's minimum. */
  jointDisp: (id: Id) => Disp | undefined;
}

/** A mode's shape along the frame: at its ends and its analysis pieces' joints. */
function modeAlong(m: Model, r: Results, id: Id, shape: ({ node: Id } & Disp)[]): Along | null {
  const f = m.frames.find((x) => x.id === id);
  const [a, b] = f ? [m.nodes.find((n) => n.id === f.nodes[0]), m.nodes.find((n) => n.id === f.nodes[1])] : [];
  if (!f || !a || !b) return null;
  const axes = localAxes(pos(a), pos(b), f.angle ?? 0);
  const at = jointPositions(m, r.mesh);
  const byNode = new Map(shape.map((d) => [d.node, d]));
  const ids = new Set<Id>(f.nodes);
  for (const el of r.mesh?.frames ?? []) if (el.parent === id) el.nodes.forEach((n) => ids.add(n));
  const rows = [...ids]
    .map((n) => ({ n, p: at.get(n), d: byNode.get(n) }))
    .filter((x): x is { n: Id; p: Vec3; d: { node: Id } & Disp } => !!x.p && !!x.d)
    .map((x) => ({ x: dot([x.p[0] - a.x, x.p[1] - a.y, x.p[2] - a.z], axes[0]), d: x.d }))
    .sort((p, q) => p.x - q.x);
  if (rows.length < 2) return null;
  return { xs: rows.map((x) => x.x), shear: null, moment: null, disp: rows.map((x) => x.d), axes, joints: [f.nodes[0], f.nodes[1]], envelope: false, jointDisp: (n) => byNode.get(n) };
}

function caseAlong(c: CaseResult, id: Id, plane: DiagramPlane): Along | null {
  const er = c.frames.find((e) => e.element === id);
  if (!er?.stations.length) return null;
  const { shear, moment } = PLANES[plane];
  const disp = new Map(c.displacements.map((d) => [d.node, d]));
  return {
    xs: er.stations.map((s) => s.x),
    shear: er.stations.map((s) => s[shear]),
    moment: er.stations.map((s) => s[moment]),
    disp: er.stations.map((s) => ({ ux: s.ux, uy: s.uy, uz: s.uz, rx: 0, ry: 0, rz: 0 })),
    axes: er.axes,
    joints: er.nodes,
    envelope: c.step === "max" || c.step === "min",
    jointDisp: (n) => disp.get(n),
  };
}

/** One diagram: a filled curve (positive and negative colours) with thin lines at the stations, or any drawing. */
function Panel(props: { title: string; box: ReactNode; length: [number, number]; cursor: number | null; onLocate(x: number): void; children(sx: (x: number) => number): ReactNode }) {
  const [x0, x1] = props.length;
  const sx = (x: number) => PAD + ((x - x0) / Math.max(1e-12, x1 - x0)) * (W - 2 * PAD);
  const dragging = useRef(false);
  const locate = (e: ReactPointerEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const px = ((e.clientX - r.left) / r.width) * W;
    props.onLocate(x0 + ((px - PAD) / (W - 2 * PAD)) * (x1 - x0));
  };
  return (
    <div className="fd-panel">
      <div className="fd-diagram">
        <div className="fd-title">{props.title}</div>
        <svg
          viewBox={`0 0 ${W} ${H}`}
          onPointerDown={(e) => {
            dragging.current = true;
            e.currentTarget.setPointerCapture(e.pointerId);
            locate(e);
          }}
          onPointerMove={(e) => dragging.current && locate(e)}
          onPointerUp={() => (dragging.current = false)}
        >
          {props.children(sx)}
          {props.cursor !== null && <line className="fd-cursor" x1={sx(props.cursor)} x2={sx(props.cursor)} y1={2} y2={H - 2} />}
        </svg>
      </div>
      <div className="fd-box">{props.box}</div>
    </div>
  );
}

/** A filled diagram, straight between stations, positive up. */
function Filled({ xs, vs, sx, down = false }: { xs: number[]; vs: number[]; sx: (x: number) => number; down?: boolean }) {
  const big = Math.max(1e-30, ...vs.map(Math.abs));
  const sy = (v: number) => H / 2 - ((down ? -1 : 1) * v * (H / 2 - PAD)) / big;
  const pts = xs.map((x, i) => `${sx(x)},${sy(vs[i])}`).join(" ");
  const area = `${sx(xs[0])},${sy(0)} ${pts} ${sx(xs[xs.length - 1])},${sy(0)}`;
  const id = `fd${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  return (
    <>
      <defs>
        <clipPath id={`${id}p`}>
          <rect x={0} y={0} width={W} height={sy(0)} />
        </clipPath>
        <clipPath id={`${id}n`}>
          <rect x={0} y={sy(0)} width={W} height={H} />
        </clipPath>
      </defs>
      <polygon points={area} className={down ? "area-neg" : "area-pos"} clipPath={`url(#${id}p)`} />
      <polygon points={area} className={down ? "area-pos" : "area-neg"} clipPath={`url(#${id}n)`} />
      {xs.map((x, i) => (
        <line key={i} className="fd-station" x1={sx(x)} x2={sx(x)} y1={sy(0)} y2={sy(vs[i])} />
      ))}
      <line className="axis" x1={sx(xs[0])} x2={sx(xs[xs.length - 1])} y1={sy(0)} y2={sy(0)} />
      <polyline points={pts} className="curve" />
    </>
  );
}

export function FrameDiagramDialog() {
  const id = useWindowItem() ?? "";
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const display = useStore((s) => s.display);
  const U = useUnits();
  const frame = model.frames.find((f) => f.id === id);
  const shown = results ? caseOf(results, display.caseId) : undefined;
  const [kind, setKind] = useState<Kind>(display.mode === "modes" ? "modal" : shown?.combination !== undefined ? "combo" : "case");
  const [key, setKey] = useState<string | null>(shown ? resultKey(shown) : null);
  const [modal, setModal] = useState<{ id: string | null; mode: number }>({ id: display.modeCase, mode: display.modeNumber ?? 1 });
  const [plane, setPlane] = useState<DiagramPlane>(display.component === "V3" || display.component === "M2" ? "minor" : display.component === "P" || display.component === "T" ? "axial" : "major");
  const [where, setWhere] = useState<"max" | "scroll">("max");
  const [loc, setLoc] = useState<number | null>(null);
  const [locText, setLocText] = useState<string | null>(null);
  const [ref, setRef] = useState<DeflectionReference>("ends");

  const cases = results?.cases.filter((c) => !c.transient) ?? [];
  const ids = (combo: boolean) => [...new Set(cases.filter((c) => (c.combination !== undefined) === combo).map((c) => c.id))];
  const caseIds = ids(false);
  const comboIds = ids(true);
  const modals = results ? [...(results.modal ? [results.modal] : []), ...(results.other_modal ?? [])] : [];
  const modalNow = results ? modalResultsFor(results, modal.id) : null;
  const chosen = kind === "modal" ? null : (cases.find((c) => resultKey(c) === key) ?? null);
  const chosenTable = useStepTable(chosen?.steps ? results : null, chosen?.steps ? chosen.id : null);

  // The values the window shows are fetched when not here yet.
  useEffect(() => {
    if (kind === "modal") void loadMode(modal.mode, modal.id);
    else if (key) void loadCase(key, ["primary", "frames"]);
  }, [kind, key, modal.id, modal.mode]);

  const pick = (k: Kind) => {
    setKind(k);
    if (k === "modal") return;
    const list = k === "combo" ? comboIds : caseIds;
    const now = chosen && list.includes(chosen.id) ? chosen : cases.find((c) => c.id === list[0]);
    setKey(now ? resultKey(now) : null);
  };
  const chooseCase = (caseId: string) => {
    const same = cases.filter((c) => c.id === caseId);
    const keep = same.find((c) => c.step === chosen?.step) ?? same[0];
    setKey(keep ? resultKey(keep) : null);
  };

  const along: Along | null = (() => {
    if (!results || !frame) return null;
    if (kind === "modal") {
      const m = modalNow?.modes.find((x) => x.mode === modal.mode) ?? modalNow?.modes[0];
      return m && !m.pending && m.shape.length ? modeAlong(model, results, id, m.shape) : null;
    }
    return chosen ? caseAlong(chosen, id, plane) : null;
  })();

  const type = frame ? frameType(model, frame) : "beam";
  const story = frame ? objectStories(model).frames.get(frame.id) : undefined;
  const typeWord = t(type === "column" ? "fd.column" : type === "brace" ? "fd.brace" : "fd.beam");
  const title = story ? t("fd.title", { type: typeWord, id, story }) : t("fd.titleNoStory", { type: typeWord, id });
  const close = () => useStore.getState().closeDialog("frameDiagram");
  const buttons = <button onClick={close}>{t("fd.done")}</button>;
  if (!frame || !results) {
    return (
      <Dialog title={title} wide buttons={buttons}>
        <p className="hint note">{t("fd.noFrame")}</p>
      </Dialog>
    );
  }

  const { shear, moment, axis } = PLANES[plane];
  const xs = along?.xs ?? [];
  const range: [number, number] = xs.length ? [xs[0], xs[xs.length - 1]] : [0, 1];
  const length = (() => {
    const [a, b] = [model.nodes.find((n) => n.id === frame.nodes[0]), model.nodes.find((n) => n.id === frame.nodes[1])];
    return a && b ? Math.hypot(b.x - a.x, b.y - a.y, b.z - a.z) : 0;
  })();
  const cursor = where === "scroll" && xs.length ? clampLocation(xs, loc ?? xs[0]) : null;
  const locate = (x: number) => {
    setWhere("scroll");
    setLoc(clampLocation(xs, x));
    setLocText(null);
  };
  // The deflection in the component's plane: a beam's major plane down positive.
  const down = plane === "major" && type === "beam";
  const sign = down ? -1 : 1;
  const project = (d: Disp) => sign * dot([d.ux, d.uy, d.uz], along?.axes[axis] ?? [0, 0, 0]);
  const deflRaw = along ? along.disp.map(project) : [];
  const storyMin = (() => {
    if (!along || ref !== "storyMin" || !story) return 0;
    const vals = objectsInStory(model, story)
      .nodes.map((n) => along.jointDisp(n))
      .filter((d): d is Disp => !!d)
      .map(project);
    return vals.length ? Math.min(...vals) : 0;
  })();
  const defl = relativeDeflection(xs, deflRaw, ref, storyMin);

  // A value box: Show Max's largest and least with their places, or the value at the cursor.
  const box = (vs: number[] | null, q: Quantity) => {
    if (!vs || !vs.length) return <span className="hint">{t("fd.none")}</span>;
    const v = (x: number) => `${U.fmt(x, q)} ${U.label(q)}`;
    const at = (x: number) => `${U.fmt(x, "distance")} ${U.label("distance")}`;
    if (cursor !== null) return <div className="fd-value">{t("fd.valueAt", { v: v(valueAt(xs, vs, cursor)), x: at(cursor) })}</div>;
    const e = extremes(xs, vs);
    return (
      <>
        <div className="fd-value">{t("fd.max", { v: v(e.max.v), x: at(e.max.x) })}</div>
        <div className="fd-value">{t("fd.min", { v: v(e.min.v), x: at(e.min.x) })}</div>
      </>
    );
  };

  const loads = along?.shear && along.moment && !along.envelope ? equivalentLoads(xs, along.shear, along.moment) : null;
  const perLength: Quantity = "forcePerLength";
  const steps = chosen ? stepsOf(results, chosen.id) : { envelope: false, steps: [] };
  const stepValue = chosen?.step === undefined ? "" : String(chosen.step);
  const planeKeys: Record<DiagramPlane, Key> = { major: "fd.planeMajor", minor: "fd.planeMinor", axial: "fd.planeAxial" };
  const refKeys: [DeflectionReference, Key][] = [
    ["absolute", "fd.refAbsolute"],
    ["frameMin", "fd.refFrameMin"],
    ["ends", "fd.refEnds"],
    ["storyMin", "fd.refStoryMin"],
  ];

  return (
    <Dialog title={title} wide buttons={buttons}>
      <div className="frame-diagram">
        <fieldset className="fd-case">
          <legend>{t("fd.case")}</legend>
          <div className="row checks">
            <label className="check">
              <input type="radio" name="fd-kind" checked={kind === "case"} disabled={!caseIds.length} onChange={() => pick("case")} /> {t("fd.loadCase")}
            </label>
            <label className="check">
              <input type="radio" name="fd-kind" checked={kind === "combo"} disabled={!comboIds.length} onChange={() => pick("combo")} /> {t("fd.loadCombo")}
            </label>
            <label className="check">
              <input type="radio" name="fd-kind" checked={kind === "modal"} disabled={!modals.length} onChange={() => pick("modal")} /> {t("fd.modalCase")}
            </label>
          </div>
          <div className="row">
            {kind === "modal" ? (
              <>
                <select aria-label={t("fd.caseName")} value={modalNow?.id ?? ""} onChange={(e) => setModal({ id: e.target.value, mode: 1 })}>
                  {modals.map((mr) => (
                    <option key={mr.id} value={mr.id}>
                      {mr.id}
                    </option>
                  ))}
                </select>
                <select aria-label={t("fd.mode")} value={modal.mode} onChange={(e) => setModal({ ...modal, mode: Number(e.target.value) })}>
                  {(modalNow?.modes ?? []).map((mm) => (
                    <option key={mm.mode} value={mm.mode}>
                      {t("fd.modeOption", { n: mm.mode })}
                    </option>
                  ))}
                </select>
              </>
            ) : (
              <>
                <select aria-label={t("fd.caseName")} value={chosen?.id ?? ""} onChange={(e) => chooseCase(e.target.value)}>
                  {(kind === "combo" ? comboIds : caseIds).map((x) => (
                    <option key={x} value={x}>
                      {x}
                    </option>
                  ))}
                </select>
                {(steps.envelope || steps.steps.length > 1 || !!chosen?.steps) && (
                  <select aria-label={t("fd.step")} value={stepValue} onChange={(e) => chosen && setKey(`${chosen.id}|${e.target.value}`)}>
                    {steps.envelope && <option value="max">{t("col.stepMax")}</option>}
                    {steps.envelope && <option value="min">{t("col.stepMin")}</option>}
                    {steps.steps.map((n) => (
                      <option key={n} value={String(n)}>
                        {chosen?.steps?.coordinate === "stage" && chosenTable
                          ? stageStepLabel({ model, caseId: chosen.id, table: chosenTable, stepNumber: n })
                          : t("fd.stepOption", { n })}
                      </option>
                    ))}
                  </select>
                )}
              </>
            )}
          </div>
        </fieldset>

        <fieldset className="fd-ends">
          <legend>{t("fd.endOffsets")}</legend>
          <div className="row">
            <button disabled={!xs.length} onClick={() => locate(range[0])}>
              {t("fd.iEnd")}
            </button>
            <output aria-label={t("fd.iEnd")}>{xs.length ? `${U.fmt(range[0], "distance")} ${U.label("distance")}` : "-"}</output>
            <button disabled={!xs.length} onClick={() => locate(range[1])}>
              {t("fd.jEnd")}
            </button>
            <output aria-label={t("fd.jEnd")}>{xs.length ? `${U.fmt(range[1], "distance")} ${U.label("distance")}` : "-"}</output>
            <span>{t("fd.length")}</span>
            <output aria-label={t("fd.length")}>{`${U.fmt(length, "distance")} ${U.label("distance")}`}</output>
          </div>
        </fieldset>

        <div className="row">
          <label className="row">
            <span>{t("fd.component")}</span>
            <select aria-label={t("fd.component")} value={plane} onChange={(e) => setPlane(e.target.value as DiagramPlane)}>
              {(Object.keys(planeKeys) as DiagramPlane[]).map((p) => (
                <option key={p} value={p}>
                  {t(planeKeys[p])}
                </option>
              ))}
            </select>
          </label>
          <fieldset className="fd-where">
            <legend>{t("fd.location")}</legend>
            <label className="check">
              <input type="radio" name="fd-where" checked={where === "max"} onChange={() => setWhere("max")} /> {t("fd.showMax")}
            </label>
            <label className="check">
              <input type="radio" name="fd-where" checked={where === "scroll"} onChange={() => setWhere("scroll")} /> {t("fd.scroll")}
            </label>
            <input
              type="number"
              aria-label={t("fd.at")}
              disabled={where !== "scroll" || !xs.length}
              value={locText ?? (cursor !== null ? U.show(cursor, "distance") : "")}
              onChange={(e) => {
                setLocText(e.target.value);
                const v = U.read(e.target.value, "distance");
                if (v !== null) setLoc(clampLocation(xs, v));
              }}
              onBlur={() => setLocText(null)}
              style={{ width: 90 }}
            />
            <span>{U.label("distance")}</span>
          </fieldset>
        </div>

        {!along ? (
          <p className="hint note">{t(kind === "modal" ? "fd.loadingMode" : "fd.loading")}</p>
        ) : (
          <>
            <Panel title={t("fd.loads")} length={range} cursor={cursor} onLocate={locate} box={loads ? <LoadsBox loads={loads} q={perLength} /> : <span className="hint">{t(along.envelope ? "fd.noLoadsEnvelope" : "fd.none")}</span>}>
              {(sx) => (loads ? <LoadsDrawing loads={loads} sx={sx} q={perLength} /> : null)}
            </Panel>
            <Panel title={t("fd.shear", { c: shear })} length={range} cursor={cursor} onLocate={locate} box={box(along.shear, frameQuantity(shear))}>
              {(sx) => (along.shear ? <Filled xs={xs} vs={along.shear} sx={sx} /> : <text x={W / 2} y={H / 2} textAnchor="middle" className="fd-note">{t("fd.noForcesMode")}</text>)}
            </Panel>
            <Panel title={t("fd.moment", { c: moment })} length={range} cursor={cursor} onLocate={locate} box={box(along.moment, frameQuantity(moment))}>
              {(sx) => (along.moment ? <Filled xs={xs} vs={along.moment} sx={sx} /> : <text x={W / 2} y={H / 2} textAnchor="middle" className="fd-note">{t("fd.noForcesMode")}</text>)}
            </Panel>
            <Panel
              title={t(down ? "fd.deflectionDown" : plane === "minor" ? "fd.deflection3" : plane === "axial" ? "fd.deflection1" : "fd.deflection2")}
              length={range}
              cursor={cursor}
              onLocate={locate}
              box={box(defl, "displacement")}
            >
              {(sx) => (
                <>
                  <Filled xs={xs} vs={defl} sx={sx} down={down} />
                  <text x={PAD} y={H - 3} className="fd-note">
                    {t("fd.iJoint", { j: along.joints[0] })}
                  </text>
                  <text x={W - PAD} y={H - 3} textAnchor="end" className="fd-note">
                    {t("fd.jJoint", { j: along.joints[1] })}
                  </text>
                </>
              )}
            </Panel>
            <div className="row checks fd-refs" role="radiogroup" aria-label={t("fd.reference")}>
              {refKeys.map(([r, k]) => (
                <label key={r} className="check">
                  <input type="radio" name="fd-ref" checked={ref === r} disabled={r === "storyMin" && !story} onChange={() => setRef(r)} /> {t(k)}
                </label>
              ))}
            </div>
          </>
        )}
        <p className="hint">{t("fd.hint")}</p>
      </div>
    </Dialog>
  );
}

/** The loads' values and the end forces that hold the frame. */
function LoadsBox({ loads, q }: { loads: NonNullable<ReturnType<typeof equivalentLoads>>; q: Quantity }) {
  const U = useUnits();
  const mq: Quantity = "moment";
  const f = (v: number, qq: Quantity) => `${U.fmt(v, qq)} ${U.label(qq)}`;
  return (
    <>
      <div className="fd-value">{t("fd.endShearI", { v: f(loads.ends.shearI, "force") })}</div>
      <div className="fd-value">{t("fd.endShearJ", { v: f(loads.ends.shearJ, "force") })}</div>
      <div className="fd-value">{t("fd.endMomentI", { v: f(loads.ends.momentI, mq) })}</div>
      <div className="fd-value">{t("fd.endMomentJ", { v: f(loads.ends.momentJ, mq) })}</div>
      {loads.blocks.length + loads.points.length === 0 && <div className="hint">{t("fd.noSpanLoads", { u: U.label(q) })}</div>}
    </>
  );
}

/** Distributed loads as filled blocks with their values, point loads and the end forces as arrows. */
function LoadsDrawing({ loads, sx, q }: { loads: NonNullable<ReturnType<typeof equivalentLoads>>; sx: (x: number) => number; q: Quantity }) {
  const U = useUnits();
  const mid = H / 2;
  const bigW = Math.max(1e-30, ...loads.blocks.map((b) => Math.abs(b.w)));
  const hOf = (w: number) => (Math.abs(w) / bigW) * (H / 2 - PAD - 8);
  const mq: Quantity = "moment";
  const arrow = (x: number, up: boolean, len: number) => {
    const [y0, y1] = up ? [mid + len, mid] : [mid - len, mid];
    const head = up ? `${x},${y1} ${x - 4},${y1 + 7} ${x + 4},${y1 + 7}` : `${x},${y1} ${x - 4},${y1 - 7} ${x + 4},${y1 - 7}`;
    return (
      <>
        <line className="fd-arrow" x1={x} x2={x} y1={y0} y2={y1} />
        <polygon className="fd-arrowhead" points={head} />
      </>
    );
  };
  // A curved arrow round an end: counterclockwise for a positive moment.
  const turn = (x: number, ccw: boolean) => {
    const r = 12;
    const [a, b] = ccw ? [`${x + r},${mid}`, `${x},${mid - r}`] : [`${x - r},${mid}`, `${x},${mid - r}`];
    return <path className="fd-arrow" d={`M ${a} A ${r} ${r} 0 0 ${ccw ? 0 : 1} ${b}`} markerEnd="url(#fd-head)" fill="none" />;
  };
  return (
    <>
      <defs>
        <marker id="fd-head" viewBox="0 0 8 8" refX="4" refY="4" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
          <path d="M 0 0 L 8 4 L 0 8 z" className="fd-arrowhead" />
        </marker>
      </defs>
      <line className="axis" x1={PAD} x2={W - PAD} y1={mid} y2={mid} />
      {loads.blocks.map((b, i) => {
        // A load along -axis (down on a beam) drawn above the frame, pressing on it; one along +axis below it.
        const h = hOf(b.w);
        const y = b.w < 0 ? mid - h : mid;
        return (
          <g key={i}>
            <rect className="fd-load" x={sx(b.x0)} y={y} width={Math.max(1, sx(b.x1) - sx(b.x0))} height={Math.max(1, h)} />
            <text className="fd-note" x={(sx(b.x0) + sx(b.x1)) / 2} y={b.w < 0 ? y - 3 : y + h + 11} textAnchor="middle">
              {`${U.fmt(Math.abs(b.w), q)} ${U.label(q)}`}
            </text>
          </g>
        );
      })}
      {loads.points.map((p, i) => (
        <g key={`p${i}`}>
          {arrow(sx(p.x), p.p > 0, 30)}
          <text className="fd-note" x={sx(p.x) + 6} y={p.p > 0 ? mid + 30 : mid - 22}>
            {`${U.fmt(Math.abs(p.p), "force")} ${U.label("force")}`}
          </text>
        </g>
      ))}
      {/* The end forces on the frame: + along the axis drawn up. */}
      {[
        { x: PAD, v: loads.ends.shearI, m: loads.ends.momentI, anchor: "start" as const },
        { x: W - PAD, v: loads.ends.shearJ, m: loads.ends.momentJ, anchor: "end" as const },
      ].map((e, i) => (
        <g key={`e${i}`}>
          {Math.abs(e.v) > 0 && arrow(e.x, e.v > 0, 26)}
          {Math.abs(e.m) > 0 && turn(e.x, e.m > 0)}
          <text className="fd-note" x={e.x + (i === 0 ? 4 : -4)} y={H - 4} textAnchor={e.anchor}>
            {`${U.fmt(Math.abs(e.v), "force")} ${U.label("force")}, ${U.fmt(Math.abs(e.m), mq)} ${U.label(mq)}`}
          </text>
        </g>
      ))}
    </>
  );
}
