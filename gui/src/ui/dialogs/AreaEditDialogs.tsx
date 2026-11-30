// Edit > Divide Areas and Edit > Merge Floor Areas.

import { useMemo, useState } from "react";

import { t, tn } from "../../i18n";
import { divideAreasBy, mergeFloorAreas, planMerge, type DivideSpec, type MergeProblem } from "../../model/areaCut";
import { storyLevels, storyAt } from "../../model/stories";
import type { Id, Model } from "../../model/types";
import { useStore } from "../../state/store";
import { Dialog, NumberField, parseNumber } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

type DivideKind = DivideSpec["kind"];

/**
 * Edit > Divide Areas: floors cut at the selected frames (optionally extended to the floor's edges) or through
 * the selected joints at an angle; quadrilaterals and triangles divided into n by m, or at the visible grid
 * lines, the selected joints on their edges and the selected frames crossing their edges.
 */
export function DivideAreasDialog() {
  const sel = useStore((s) => s.selection);
  const [kind, setKind] = useState<DivideKind>("frames");
  const [extend, setExtend] = useState(false);
  const [angle, setAngle] = useState("0");
  const [n1, setN1] = useState("2");
  const [n2, setN2] = useState("2");
  const [grid, setGrid] = useState(true);
  const [onJoints, setOnJoints] = useState(false);
  const [onFrames, setOnFrames] = useState(false);
  const [error, setError] = useState("");
  const apply = (ok: boolean) => {
    let spec: DivideSpec;
    if (kind === "frames") {
      if (!sel.frames.length) return setError(t("dv.needFrames"));
      spec = { kind, frames: sel.frames, extend };
    } else if (kind === "joints") {
      const a = parseNumber(angle);
      if (a === null) return setError(t("dlg.enterNumbers"));
      if (!sel.nodes.length) return setError(t("dv.needJoints"));
      spec = { kind, nodes: sel.nodes, angle: a };
    } else if (kind === "count") {
      const [a, b] = [Number(n1), Number(n2)];
      if (![a, b].every((n) => Number.isInteger(n) && n >= 1 && n <= 50)) return setError(t("as.divideError"));
      spec = { kind, n1: a, n2: b };
    } else {
      if (!grid && !onJoints && !onFrames) return setError(t("dv.needPoints"));
      spec = { kind, grid, nodes: onJoints ? sel.nodes : [], frames: onFrames ? sel.frames : [] };
    }
    let made: Id[] = [];
    let divided = 0;
    let skipped: Id[] = [];
    const s = useStore.getState();
    const done = s.edit((m) => {
      const r = divideAreasBy(m, sel.areas, spec);
      made = r.ids;
      divided = r.divided;
      skipped = r.skipped;
      return divided ? r.model : m;
    });
    if (!done) return;
    if (!divided) return setError(skipped.length ? t("dv.noneSkipped", { n: skipped.length }) : t("dv.none"));
    setError("");
    useStore.getState().select(
      made.map((id) => ({ kind: "area" as const, id })),
      "replace",
    );
    useStore.getState().notify(
      [tn("dv.done", divided), skipped.length ? t("dv.skipped", { n: skipped.length }) : ""].filter(Boolean).join(" "),
    );
    if (ok) close();
  };
  const radio = (k: DivideKind, label: Parameters<typeof t>[0]) => (
    <label className="check">
      <input type="radio" name="divide-kind" checked={kind === k} onChange={() => setKind(k)} /> {t(label)}
    </label>
  );
  return (
    <Dialog
      title={tn("as.divideTitle", sel.areas.length)}
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dv.close")}</button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
        </>
      }
    >
      <div className="divide-options">
        {radio("frames", "dv.frames")}
        <label className="check indent">
          <input type="checkbox" checked={extend} disabled={kind !== "frames"} onChange={(e) => setExtend(e.target.checked)} /> {t("dv.extend")}
        </label>
        <div className="row">
          {radio("joints", "dv.joints")}
          <NumberField label={t("dv.angle")} value={angle} onChange={setAngle} unit="°" width={70} disabled={kind !== "joints"} />
        </div>
        <div className="row">
          {radio("count", "dv.count")}
          <NumberField label={t("as.divideN1")} value={n1} onChange={setN1} width={50} disabled={kind !== "count"} />
          <NumberField label={t("as.divideN2")} value={n2} onChange={setN2} width={50} disabled={kind !== "count"} />
        </div>
        {radio("points", "dv.points")}
        <label className="check indent">
          <input type="checkbox" checked={grid} disabled={kind !== "points"} onChange={(e) => setGrid(e.target.checked)} /> {t("dv.grid")}
        </label>
        <label className="check indent">
          <input type="checkbox" checked={onJoints} disabled={kind !== "points"} onChange={(e) => setOnJoints(e.target.checked)} /> {t("dv.onJoints")}
        </label>
        <label className="check indent">
          <input type="checkbox" checked={onFrames} disabled={kind !== "points"} onChange={(e) => setOnFrames(e.target.checked)} /> {t("dv.onFrames")}
        </label>
      </div>
      <p className="hint">{t("dv.hint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

const WHY: Record<MergeProblem, Parameters<typeof t>[0]> = {
  notFloors: "mg.whyNotFloors",
  notFlat: "mg.whyNotFlat",
  hole: "mg.whyHole",
  shape: "mg.whyShape",
};

const label = (m: Model, kind: "areas" | "nodes", id: Id) => {
  const o = kind === "areas" ? m.areas.find((a) => a.id === id) : m.nodes.find((n) => n.id === id);
  return o?.label ?? id;
};

/**
 * Edit > Merge Floor Areas: the selected floors that share edges become one area each group (common edges
 * removed), with the assignments of the floor chosen. A plan of the floors or of the merged areas, with joint and
 * area names; the lists of selected floors and of the areas the merge makes.
 */
export function MergeFloorAreasDialog() {
  const model = useStore((s) => s.model);
  const ids = useStore((s) => s.selection.areas);
  const floors = useMemo(() => planMerge(model, ids), [model, ids]);
  const candidates = useMemo(() => [...floors.groups.flatMap((g) => g.areas), ...floors.alone, ...floors.refused.flatMap((r) => r.areas)], [floors]);
  const [from, setFrom] = useState<Id>(() => floors.groups[0]?.areas[0] ?? candidates[0] ?? "");
  const plan = useMemo(() => planMerge(model, ids, from), [model, ids, from]);
  const [view, setView] = useState<"selected" | "merged">("selected");
  const [showJoints, setShowJoints] = useState(true);
  const [showAreas, setShowAreas] = useState(true);
  const [fill, setFill] = useState(true);
  const [error, setError] = useState("");
  const levels = storyLevels(model);
  const firstArea = model.areas.find((a) => a.id === candidates[0]);
  const z = firstArea ? model.nodes.find((n) => n.id === firstArea.nodes[0])?.z ?? 0 : 0;
  const story = storyAt(levels, z);
  // The polygons to draw: the selected floors, or the merged outlines (and the floors left as they are).
  const polys: { id: string; name: string; nodes: Id[] }[] =
    view === "selected"
      ? candidates.map((id) => ({ id, name: label(model, "areas", id), nodes: model.areas.find((a) => a.id === id)!.nodes }))
      : [
          ...plan.groups.map((g, i) => ({ id: `m${i}`, name: t("mg.merged", { n: i + 1 }), nodes: g.nodes })),
          ...[...plan.alone, ...plan.refused.flatMap((r) => r.areas)].map((id) => ({ id, name: label(model, "areas", id), nodes: model.areas.find((a) => a.id === id)!.nodes })),
        ];
  const xy = (n: Id): [number, number] => {
    const p = model.nodes.find((x) => x.id === n)!;
    return [p.x, p.y];
  };
  const all = polys.flatMap((p) => p.nodes.map(xy));
  const xs = all.map((p) => p[0]);
  const ys = all.map((p) => p[1]);
  const [x0, x1, y0, y1] = all.length ? [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)] : [0, 1, 0, 1];
  const span = Math.max(x1 - x0, y1 - y0, 1e-6);
  const pad = span * 0.08;
  const W = 520;
  const H = 300;
  const k = Math.min((W - 40) / (x1 - x0 + 2 * pad || 1), (H - 30) / (y1 - y0 + 2 * pad || 1));
  const sx = (x: number) => 20 + (x - x0 + pad) * k;
  const sy = (y: number) => H - 15 - (y - y0 + pad) * k;
  const corners = [...new Set(polys.flatMap((p) => p.nodes))];
  const ok = () => {
    if (!plan.groups.length) return setError(t("mg.nothing"));
    let made: Id[] = [];
    const done = useStore.getState().edit((m) => {
      const r = mergeFloorAreas(m, planMerge(m, ids, from));
      made = r.ids;
      return r.model;
    });
    if (!done) return;
    useStore.getState().select(
      made.map((id) => ({ kind: "area" as const, id })),
      "replace",
    );
    useStore.getState().notify(tn("mg.done", made.length));
    close();
  };
  return (
    <Dialog
      title={t("mg.title")}
      wide
      buttons={
        <>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <svg className="merge-plan" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("mg.plan")}>
        {polys.map((p) => {
          const pts = p.nodes.map(xy);
          const cx = pts.reduce((s, q) => s + q[0], 0) / pts.length;
          const cy = pts.reduce((s, q) => s + q[1], 0) / pts.length;
          return (
            <g key={p.id}>
              <polygon points={pts.map((q) => `${sx(q[0])},${sy(q[1])}`).join(" ")} className={fill ? "merge-area filled" : "merge-area"} />
              {showAreas && (
                <text x={sx(cx)} y={sy(cy)} className="merge-area-name">
                  {p.name}
                </text>
              )}
            </g>
          );
        })}
        {corners.map((n) => {
          const [x, y] = xy(n);
          return (
            <g key={n}>
              <circle cx={sx(x)} cy={sy(y)} r={2} className="merge-joint" />
              {showJoints && (
                <text x={sx(x) + 3} y={sy(y) - 3} className="merge-joint-name">
                  {label(model, "nodes", n)}
                </text>
              )}
            </g>
          );
        })}
      </svg>
      <div className="row merge-options">
        <span>
          {t("mg.story")}: {story || "—"} ({t("mg.level")} {Number(z.toPrecision(6))})
        </span>
        <label className="check">
          <input type="checkbox" checked={showJoints} onChange={(e) => setShowJoints(e.target.checked)} /> {t("mg.showJoints")}
        </label>
        <label className="check">
          <input type="checkbox" checked={showAreas} onChange={(e) => setShowAreas(e.target.checked)} /> {t("mg.showAreas")}
        </label>
        <label className="check">
          <input type="checkbox" checked={fill} onChange={(e) => setFill(e.target.checked)} /> {t("mg.fill")}
        </label>
      </div>
      <div className="row merge-options">
        <label className="row">
          <span>{t("mg.from")}</span>
          <select aria-label={t("mg.from")} value={from} onChange={(e) => setFrom(e.target.value)}>
            {candidates.map((id) => (
              <option key={id} value={id}>
                {label(model, "areas", id)}
              </option>
            ))}
          </select>
        </label>
        <label className="check">
          <input type="radio" name="merge-view" checked={view === "selected"} onChange={() => setView("selected")} /> {t("mg.viewSelected")}
        </label>
        <label className="check">
          <input type="radio" name="merge-view" checked={view === "merged"} onChange={() => setView("merged")} /> {t("mg.viewMerged")}
        </label>
      </div>
      <div className="row merge-lists">
        <table className="data">
          <caption>{t("mg.selectedList")}</caption>
          <thead>
            <tr>
              <th>{t("mg.name")}</th>
              <th>{t("mg.section")}</th>
            </tr>
          </thead>
          <tbody>
            {candidates.map((id) => (
              <tr key={id}>
                <td>{label(model, "areas", id)}</td>
                <td>{model.areas.find((a) => a.id === id)?.section || "None"}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <table className="data">
          <caption>{t("mg.mergedList")}</caption>
          <thead>
            <tr>
              <th>{t("mg.name")}</th>
              <th>{t("mg.of")}</th>
            </tr>
          </thead>
          <tbody>
            {plan.groups.map((g, i) => (
              <tr key={i}>
                <td>{t("mg.merged", { n: i + 1 })}</td>
                <td>{g.areas.map((id) => label(model, "areas", id)).join(", ")}</td>
              </tr>
            ))}
            {plan.refused.map((r, i) => (
              <tr key={`r${i}`}>
                <td>{t(WHY[r.why])}</td>
                <td>{r.areas.map((id) => label(model, "areas", id)).join(", ")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {plan.alone.length > 0 && <p className="hint note">{t("mg.alone", { list: plan.alone.map((id) => label(model, "areas", id)).join(", ") })}</p>}
      <p className="hint">{t("mg.hint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
