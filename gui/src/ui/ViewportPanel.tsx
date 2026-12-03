// Hosts the viewport: feeds it scene data from the store and turns its events into edits.

import type { Quantity } from "../units/units";
import { useEffect, useMemo, useRef, useState } from "react";

import { kindsForDisplay, loadCase, loadMode, useCursor } from "../actions";
import { t } from "../i18n";
import { BackendError, backend } from "../ipc/backend";
import { hasKind, kindsOfCase, plain, withKind } from "../ipc/resultCases";
import { addAreaAt } from "../model/areaOps";
import { sameLabel } from "../model/labels";
import { dist, pos } from "../model/geometry";
import { modelUnits } from "../units/display";
import { SAME_POINT, addFrame, addLink, addNode, nodeById, normalizeModel } from "../model/ops";
import type { Disp, Results, ResultKind, Vec3 } from "../model/types";
import { CONTOUR_BANDS, CONTOUR_COLORS } from "../scene/areas";
import { fmt } from "../scene/format";
import { MAX_TEXTS, buildModelScene, modelStyles, type StiffZone } from "../scene/buildModelScene";
import { buildResultsScene, crackedUnit, type ResultsScene } from "../scene/buildResultsScene";
import { inView, snapPoints } from "../scene/view";
import { COLORS, setSceneTheme } from "../scene/palette";
import { snapStep, usePrefs, useTheme } from "../state/prefs";
import { selectionKey, useStore } from "../state/store";
import { emptyScene, pickKey, type PickRef, type SceneData } from "../scene/types";
import { safely } from "./ErrorGuard";
import { ContextMenu } from "./ContextMenu";
import { viewMenuItems } from "./viewMenu";
import { PROPERTY_MIME, assignProperty, type PropertyDrag } from "./assignProperty";
import { busy } from "../state/busy";
import type { ClickEvent, Viewport } from "../viewport/Viewport";
import { ThreeViewport } from "../viewport/three/ThreeViewport";
import { shellQuantity } from "../units/format";
import { useUnits } from "../units/useUnits";

declare global {
  interface Window {
    /** Test hooks: screen position of a model point, the app state and preferences, and loading a model file's JSON. */
    __osab?: {
      project(p: Vec3): { x: number; y: number } | null;
      state: typeof useStore.getState;
      prefs: typeof usePrefs.getState;
      open(raw: unknown, name: string): void;
      /**
       * The current results with every case's values (results on demand fetches them all), or only the result
       * kinds named (and mode shapes when `shapes`): a building's every kind is far more than a test compares.
       */
      allResults(only?: { kinds: ResultKind[]; shapes: boolean }): Promise<Results | null>;
    };
  }
}

/**
 * Ends Draw Area (an area or an opening; Enter, Finish in the right-click menu, or a click on the first corner):
 * three or more corners make the area, with its missing joints, in one undoable edit; fewer are dropped.
 */
export function finishArea() {
  const s = useStore.getState();
  const corners = s.areaCorners;
  s.setAreaCorners([]);
  if (s.tool === "area" && corners.length >= 3) {
    s.edit((m) => addAreaAt(m, corners, s.drawProps.areaSection, { opening: !!s.drawProps.opening }).model);
  }
}

/** Ends what is being drawn (Enter, or Finish in the right-click menu): a frame or link chain, a measure, an area. */
export function finishDrawing() {
  const s = useStore.getState();
  s.setChainStart(null);
  s.setMeasureStart(null);
  finishArea();
}

/** Drops what is being drawn and not finished (Cancel in the right-click menu): an area's corners, a chain's start. */
export function cancelDrawing() {
  const s = useStore.getState();
  s.setChainStart(null);
  s.setMeasureStart(null);
  s.setAreaCorners([]);
}

/** The picked objects, with those of the same label on every story in All stories mode. */
export function withSameLabel(picks: PickRef[]): PickRef[] {
  const s = useStore.getState();
  if (!s.allStories || !picks.length) return picks;
  const ids = { nodes: [] as string[], frames: [] as string[], links: [] as string[], areas: [] as string[] };
  for (const p of picks) ids[selectionKey[p.kind]].push(p.id);
  const all = sameLabel(s.model, ids);
  const kinds = { nodes: "node", frames: "frame", links: "link", areas: "area" } as const;
  return (Object.keys(kinds) as (keyof typeof kinds)[]).flatMap((k) => all[k].map((id) => ({ kind: kinds[k], id }) as PickRef));
}

/**
 * The model point of a click while drawing or picking: a snap point, a clicked joint, or the point under the mouse
 * (none when drawing uses snaps only).
 */
function clickPoint(e: ClickEvent): Vec3 | null {
  const s = useStore.getState();
  let point: Vec3 | null = e.snap;
  if (!point && e.pick?.kind === "node") {
    const n = nodeById(s.model, e.pick.id);
    if (n) point = pos(n);
  }
  // Draw > Snap Options > snaps only: no free points between the snaps.
  if (!point && usePrefs.getState().snaps.only) return null;
  return point ?? e.point;
}

function onClick(e: ClickEvent) {
  const s = useStore.getState();
  if (s.pick) {
    // Points for a dialog (Move, Replicate).
    const p = clickPoint(e);
    if (p) s.addPickPoint(p);
    else s.notify(t("vp.click3d"));
    return;
  }
  if (s.tool === "select") {
    if (e.pick) {
      // Clicking an object adds it to the selection (or removes it again).
      s.select(withSameLabel([e.pick]), "toggle");
      if ((e.pick.kind === "frame" || e.pick.kind === "link") && s.results && s.display.mode === "forces") s.setMemberPanel(e.pick.id);
    }
    return;
  }
  const point = clickPoint(e);
  if (!point) {
    s.notify(t("vp.click3d"));
    return;
  }
  if (s.tool === "measure") {
    // Measure: the first click sets the start, the second gives the distance (the model is not changed).
    const a = s.measureStart;
    if (!a) {
      s.setMeasureStart(point);
      s.notify(t("measure.second"));
      return;
    }
    const U = modelUnits(s.model);
    const f = (v: number) => U.fmt(v, "distance");
    s.notify(t("measure.result", { d: f(dist(a, point)), dx: f(point[0] - a[0]), dy: f(point[1] - a[1]), dz: f(point[2] - a[2]), unit: U.label("distance") }));
    s.setMeasureStart(null);
    return;
  }
  if (s.tool === "joint") {
    s.edit((m) => addNode(m, point, { free: true }).model);
    return;
  }
  if (s.tool === "area") {
    // Collect corners until Enter, Finish in the right-click menu or a click on the first corner.
    const corners = s.areaCorners;
    if (corners.length >= 3 && dist(corners[0], point) <= SAME_POINT) return finishArea();
    if (corners.some((c) => dist(c, point) <= SAME_POINT)) return;
    s.setAreaCorners([...corners, point]);
    return;
  }
  // Draw Frame / Draw Rigid Link: each click adds a member (or link) from the previous joint, until Esc
  // or right-click.
  let nodeId = "";
  const ok = s.edit((m) => {
    const r = addNode(m, point);
    nodeId = r.id;
    if (s.chainStart === null || s.chainStart === r.id) return r.model;
    if (s.tool === "link") return addLink(r.model, s.chainStart, r.id, s.drawProps.linkProperty || null).model;
    return addFrame(r.model, s.chainStart, r.id, s.drawProps).model;
  });
  if (ok) useStore.getState().setChainStart(nodeId);
}

/** Each view's viewport, by its place in the store's views (the test hooks and View > Zoom act on the active one). */
const viewports = new Map<number, Viewport>();

export function ViewportPanel({ index = 0 }: { index?: number }) {
  const host = useRef<HTMLDivElement>(null);
  const vp = useRef<Viewport | null>(null);
  const model = useStore((s) => s.model);
  const selection = useStore((s) => s.selection);
  const highlight = useStore((s) => s.highlight);
  const view = useStore((s) => s.views[index] ?? s.view);
  const active = useStore((s) => s.activeView === index);
  const display = useStore((s) => s.display);
  const results = useStore((s) => s.results);
  const tool = useStore((s) => s.tool);
  const chainStart = useStore((s) => s.chainStart);
  const areaCorners = useStore((s) => s.areaCorners);
  const measureStart = useStore((s) => s.measureStart);
  const hidden = useStore((s) => s.hidden);
  const meshView = useStore((s) => s.meshView);
  const pick = useStore((s) => s.pick);
  const [menu, setMenu] = useState<{ x: number; y: number; drawing: boolean } | null>(null);
  const step = usePrefs(snapStep);
  const snapsOn = usePrefs((p) => p.snaps);
  const theme = useTheme();
  // Scene colours follow the theme; the scenes below depend on `theme` so they rebuild.
  setSceneTheme(theme);

  useEffect(() => {
    const v = new ThreeViewport(host.current!);
    vp.current = v;
    viewports.set(index, v);
    // A view made beside others (or moved into the side-by-side layout) gets the model's scene in its own effects
    // after its first fit: fit it once more when it has drawn.
    const refit = useStore.getState().views.length > 1 ? requestAnimationFrame(() => requestAnimationFrame(() => v.zoomToFit())) : 0;
    const offs = [
      v.on("click", onClick),
      v.on("box", (e) => {
        // A box adds what lies wholly inside it; Shift + box takes off the selection what it touches.
        if (useStore.getState().tool === "select") useStore.getState().select(withSameLabel(e.picks), e.shift ? "remove" : "add");
      }),
      v.on("hover", (p) => useStore.getState().setHover(p)),
      v.on("cursor", (p, snapped) => useCursor.setState({ p, snapped })),
      // Right click without drag: an object's properties window (Select tool, nothing being drawn), else the view's menu.
      v.on("context", (e) => {
        const s = useStore.getState();
        if (s.pick) return;
        const drawing = !!(s.chainStart || s.measureStart || s.areaCorners.length);
        if (!drawing && s.tool === "select" && e.pick) return s.openDialog("objectProps", pickKey(e.pick));
        setMenu({ x: e.clientX, y: e.clientY, drawing });
      }),
    ];
    window.__osab = {
      project: (p) => (viewports.get(useStore.getState().activeView) ?? v).project(p),
      state: useStore.getState,
      prefs: usePrefs.getState,
      open: (raw, name) => useStore.getState().load(normalizeModel(raw), name, null),
      allResults: async (only) => {
        const r = useStore.getState().results;
        if (!r) return null;
        const shapes = only?.shapes ?? true;
        const modal = r.modal && { ...r.modal, modes: await Promise.all(r.modal.modes.map(async (m, i) => (m.pending && shapes ? { ...m, shape: await backend.modeShape(i), pending: false } : m))) };
        // Every kind of every case (tests compare all of them), or the kinds asked for.
        const cases = await Promise.all(
          r.cases.map(async (c, i) => {
            let out = c;
            for (const kind of kindsOfCase(r, c))
              if (!hasKind(out, kind) && (!only || only.kinds.includes(kind))) out = withKind(out, kind, await backend.resultKind(i, kind));
            return out;
          }),
        );
        return plain({ ...r, ...(modal ? { modal } : {}), cases });
      },
    };
    // View > Zoom acts on the active view.
    const fit = () => useStore.getState().activeView === index && v.zoomToFit();
    const zoom = (e: Event) => useStore.getState().activeView === index && v.zoomBy((e as CustomEvent<number>).detail);
    window.addEventListener("osab-fit", fit);
    window.addEventListener("osab-zoom", zoom);
    return () => {
      window.removeEventListener("osab-fit", fit);
      window.removeEventListener("osab-zoom", zoom);
      offs.forEach((f) => f());
      cancelAnimationFrame(refit);
      if (viewports.get(index) === v) viewports.delete(index);
      v.dispose();
      vp.current = null;
    };
  }, []);

  // Automatic stiff zones (sections with `stiff_zone`): the mesh step works them out, a moment after an edit.
  const [stiffZones, setStiffZones] = useState<StiffZone[]>([]);
  const wantsZones = model.sections.some((s) => s.stiff_zone) || model.area_sections.some((s) => s.stiff_zone);
  useEffect(() => {
    if (!wantsZones) {
      setStiffZones((z) => (z.length ? [] : z));
      return;
    }
    let live = true;
    const timer = setTimeout(() => {
      backend.stiffZones(model).then(
        (z) => live && setStiffZones(z),
        () => live && setStiffZones([]),
      );
    }, 150);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [model, wantsZones]);

  // View > Show Analysis Mesh: the run's mesh, or the mesh step's alone before a run.
  const options = display.options;
  const mesh = options.mesh ? (results?.mesh ?? meshView) : null;
  useEffect(() => {
    if (!options.mesh || results || meshView) return;
    const m = model;
    busy("meshing", () => backend.mesh(m)).then(
      (v) => useStore.getState().model === m && useStore.getState().setMeshView(v.mesh),
      (e) => useStore.getState().notify(e instanceof BackendError ? e.report.message : String(e), "error"),
    );
  }, [options.mesh, results, meshView, model]);

  const showResults = results !== null && display.mode !== "model";
  // Results on demand: the case shown is fetched when its values are not here yet.
  useEffect(() => {
    void loadCase(display.caseId, kindsForDisplay(display.mode));
  }, [results, display.caseId, display.mode]);
  // The mode shown: its shape is fetched when it is not here yet.
  useEffect(() => {
    if (showResults && display.mode === "modes") void loadMode(display.modeNumber);
  }, [results, showResults, display.mode, display.modeNumber]);
  // Display > Mode Shape, animated: the shape swings between +1 and -1 times its scale (the viewport moves
  // the drawn shape; nothing is built again).
  const animating = showResults && display.mode === "modes" && display.animate;
  useEffect(() => {
    if (!animating) {
      vp.current?.setSwing(1);
      return;
    }
    let frame = 0;
    const start = performance.now();
    const step = (now: number) => {
      vp.current?.setSwing(Math.cos((2 * Math.PI * (now - start)) / 1600));
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => {
      cancelAnimationFrame(frame);
      vp.current?.setSwing(1);
    };
  }, [animating]);
  // The model is drawn without the selection; the selected and highlighted objects only change their looks.
  const sceneOptions = { view, loadsPattern: display.loadsPattern, loadTypes: display.loadTypes, dimmed: showResults, hidden, options, mesh, decimals: display.decimals };
  const base = useMemo(
    () =>
      safely(
        t("err.whatModel"),
        () => buildModelScene(model, { ...sceneOptions, selection: {}, highlight: {}, stiffZones }),
        () => ({ scene: emptyScene(), bounds: { min: [0, 0, 0] as Vec3, max: [1, 1, 1] as Vec3 }, size: 1, textsLeftOut: 0 }),
      ),
    [model, view, display.loadsPattern, display.loadTypes, showResults, hidden, options, mesh, theme, display.decimals, stiffZones],
  );
  const styles = useMemo(
    () => safely(t("err.whatModel"), () => modelStyles(model, { ...sceneOptions, selection, highlight }), () => new Map()),
    [model, view, selection, highlight, display.loadsPattern, showResults, hidden, options, mesh, theme],
  );
  // Too many object texts for one view: say how many were left out.
  const leftOut = base.textsLeftOut;
  const capped = leftOut > 0;
  useEffect(() => {
    if (capped) useStore.getState().notify(t("vo.capped", { n: leftOut, max: MAX_TEXTS }));
  }, [capped]);
  // The results scene: its legend, and its items handed to the viewport once (it keeps only what it draws;
  // asked again, e.g. by a new viewport, they are built again).
  // On the model view after a run it holds the centres of mass and rigidity only.
  const overlay = useMemo(() => {
    if (!results) return null;
    const build = () =>
      safely(t("err.whatResults"), () => buildResultsScene(model, results, {
        view,
        mode: display.mode,
        caseId: display.caseId,
        component: display.component,
        scale: display.scale,
        modeNumber: display.modeNumber,
        showValues: display.showValues,
        tensionSide: true,
        reactionComponents: display.reactionComponents,
        contourRange: display.contourRange,
        deformedContour: display.deformedContour,
        size: base.size,
        hidden,
        shellComponent: display.shellComponent,
        averaged: display.averaged,
        crackedDir: display.crackedDir,
        crackedShow: display.crackedShow,
        crackedOf: display.crackedOf,
        hiddenTypes: options.hiddenTypes,
        decimals: display.decimals,
      }), (): ResultsScene => ({ scene: emptyScene(), maxValue: 0 }));
    const first = build();
    let built: SceneData | null = first.scene;
    const joints = first.joints ?? [];
    const scene = () => {
      const d = built ?? build().scene;
      built = null;
      return d;
    };
    return { legend: first.legend, maxValue: first.maxValue, scene, joints };
  }, [showResults, results, model, view, display.mode, display.caseId, display.component, display.scale, display.modeNumber, display.showValues, display.tensionSide, display.shellComponent, display.averaged, display.crackedDir, display.crackedShow, display.crackedOf, options.hiddenTypes, base.size, hidden, theme, display.decimals, display.reactionComponents, display.contourRange, display.deformedContour]);

  useEffect(() => {
    vp.current?.setColors(COLORS.background, COLORS.hover);
  }, [theme]);

  const sizes = usePrefs((p) => p.sizes);
  useEffect(() => {
    vp.current?.setSizes(sizes);
  }, [sizes]);

  useEffect(() => {
    safely(t("err.whatView"), () => vp.current?.setScene(base.scene, overlay?.scene ?? null), () => undefined);
  }, [base, overlay]);

  useEffect(() => {
    vp.current?.setStyles(styles);
  }, [styles]);

  // Perspective or parallel 3D view (before the view is set, so a new 3D view starts with the right camera).
  useEffect(() => {
    vp.current?.setParallel(options.parallel);
  }, [options.parallel]);

  // Fit when the view changes or a model is loaded; otherwise keep the user's zoom.
  const loadId = useStore((s) => s.loadId);
  const lastFit = useRef("");
  useEffect(() => {
    const key = `${view.kind}:${view.at}:${loadId}`;
    vp.current?.setView(view, base.bounds, key !== lastFit.current);
    lastFit.current = key;
  }, [view, base.bounds, loadId]);

  useEffect(() => {
    const drawing = tool !== "select" || pick !== null;
    const hiddenNodes = new Set(hidden.nodes);
    const joints = model.nodes.filter((n) => !hiddenNodes.has(n.id)).map(pos);
    // The deformed shape: hovering snaps to its joints (mesh joints too) to show their displacements.
    const deformedSnap = !drawing && !!overlay?.joints.length;
    // Drawing: the snap points chosen in Draw > Snap Options (grid crossings, joints, members' midpoints).
    const mid = (f: (typeof model.frames)[number]): Vec3 | null => {
      const [a, b] = f.nodes.map((n) => nodeById(model, n));
      return a && b ? [(a.x + b.x) / 2, (a.y + b.y) / 2, (a.z + b.z) / 2] : null;
    };
    const drawSnaps = [
      ...(snapsOn.grid ? snapPoints(model, view) : []),
      ...(snapsOn.joints ? joints.filter((p) => inView(p, view)) : []),
      ...(snapsOn.midpoints ? model.frames.map(mid).filter((p): p is Vec3 => !!p && inView(p, view)) : []),
    ];
    const snaps = drawing ? drawSnaps : deformedSnap ? overlay!.joints.map((j) => j.at) : [];
    vp.current?.setSnapPoints(snaps);
    const start = chainStart ? nodeById(model, chainStart) : undefined;
    vp.current?.setInteraction({
      pick: drawing ? "nodes" : "all",
      snap: drawing || deformedSnap,
      snapOnly: !drawing || snapsOn.only,
      step,
      box: !drawing,
      rubber: pick ? pick.points : tool === "area" ? areaCorners : tool === "measure" ? (measureStart ? [measureStart] : []) : (tool === "frame" || tool === "link") && start ? [pos(start)] : [],
      rubberClosed: !pick && tool === "area",
    });
  }, [tool, model, view, chainStart, areaCorners, measureStart, step, hidden, pick, overlay, snapsOn]);

  // The joint the cursor snapped to on the deformed shape, and where its label goes on screen.
  const cursor = useCursor((c) => (c.snapped ? c.p : null));
  const snappedJoint = useMemo(() => (cursor && overlay ? (overlay.joints.find((j) => j.at === cursor) ?? null) : null), [cursor, overlay]);
  const jointLabelAt = snappedJoint ? vp.current?.project(snappedJoint.at) : null;
  useEffect(() => {
    useCursor.setState({ joint: snappedJoint?.p ?? null });
  }, [snappedJoint]);

  const legend = overlay?.legend;
  return (
    <div
      className={`viewport tool-${tool}${active ? " active-view" : ""}`}
      onPointerDownCapture={() => useStore.getState().setActiveView(index)}
      ref={host}
      data-testid="viewport"
      // A property dragged from the Model Explorer: assigned to the selection, or to the object it is dropped on.
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes(PROPERTY_MIME)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
      }}
      onDrop={(e) => {
        const data = e.dataTransfer.getData(PROPERTY_MIME);
        if (!data) return;
        e.preventDefault();
        const r = e.currentTarget.getBoundingClientRect();
        assignProperty(JSON.parse(data) as PropertyDrag, vp.current?.objectAt(e.clientX - r.left, e.clientY - r.top) ?? null);
      }}
    >
      {snappedJoint && jointLabelAt && <JointValues joint={snappedJoint} at={jointLabelAt} size={{ w: host.current?.clientWidth ?? 0, h: host.current?.clientHeight ?? 0 }} />}
      {legend && <ContourLegend min={legend.min} max={legend.max} q={display.mode === "deformed" ? "displacement" : display.mode === "cracked" ? null : shellQuantity(display.shellComponent)} unit={display.mode === "cracked" && results ? crackedUnit(results, display.crackedShow, display.crackedOf, modelUnits(model).system === "US") : undefined} />}
      {menu && <ContextMenu x={menu.x} y={menu.y} items={viewMenuItems(menu.drawing)} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** A joint's six displacements next to it (the deformed shape, hovering snapped to the joint). */
function JointValues({ joint, at, size }: { joint: { id: string; d: Disp }; at: { x: number; y: number }; size: { w: number; h: number } }) {
  const U = useUnits();
  const row = (k: keyof Disp, q: Quantity) => `${k.toUpperCase()} ${U.fmt(joint.d[k], q)} ${U.label(q)}`;
  return (
    // Below and right of the joint, flipped near the view's bottom or right edge so it stays in view.
    <div
      className="joint-values"
      data-testid="joint-values"
      style={{
        ...(at.x > size.w - 190 ? { right: size.w - at.x + 12 } : { left: at.x + 12 }),
        ...(at.y > size.h - 130 ? { bottom: size.h - at.y + 12 } : { top: at.y + 12 }),
      }}
    >
      <b>{t("vp.jointValues", { id: joint.id })}</b>
      {(["ux", "uy", "uz"] as const).map((k) => (
        <div key={k}>{row(k, "displacement")}</div>
      ))}
      {(["rx", "ry", "rz"] as const).map((k) => (
        <div key={k}>{row(k, "rotation")}</div>
      ))}
    </div>
  );
}

/** Colour scale of the shell contours, high at the top (`q` null: plain numbers in `unit`, factors when none). */
function ContourLegend({ min, max, q, unit }: { min: number; max: number; q: Quantity | null; unit?: string }) {
  const U = useUnits();
  const range = Math.max(Math.abs(min), Math.abs(max));
  const label = (v: number) => (q ? U.fmt(v, q, range) : fmt(v, 0, 3));
  // Top to bottom: above the range, its bands from the maximum down, below the range. A value stands at the
  // edge between two colours (the reference's colour bar, standing up).
  const colours = [...CONTOUR_COLORS].reverse();
  const edges = Array.from({ length: CONTOUR_BANDS + 1 }, (_, i) => max - ((max - min) * i) / CONTOUR_BANDS);
  return (
    <div className="contour-legend" data-testid="contour-legend">
      <div className="legend-unit">{q ? U.label(q) : (unit ?? t("side.factor"))}</div>
      <div className="legend-bar">
        <div className="legend-swatches">
          {colours.map((c, i) => (
            <span key={i} className="swatch" style={{ background: c }} />
          ))}
        </div>
        <div className="legend-edges">
          {edges.map((v, i) => (
            <span key={i} style={{ top: `${((i + 1) * 100) / colours.length}%` }}>
              {label(v)}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

/** Fits the whole model in the view (View > Zoom to Fit). */
export function zoomToFit() {
  window.dispatchEvent(new Event("osab-fit"));
}
