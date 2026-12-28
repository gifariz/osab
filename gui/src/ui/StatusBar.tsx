import { useEffect, useState } from "react";

import { useCursor } from "../actions";
import { runCommand } from "../commands/registry";
import { isDemo } from "../demo";
import { t, tn, type Key } from "../i18n";
import { backend } from "../ipc/backend";
import { objectTypes, typeName } from "../model/objectTypes";
import { linkLength, memberLength, nodeById } from "../model/ops";
import { stageShellThickness } from "../model/stages";
import { shellValue } from "../scene/areas";
import { shellQuantity } from "../units/format";
import { useUnits } from "../units/useUnits";
import { frameQuantity } from "../units/display";
import type { Quantity } from "../units/units";
import { busyKey, useBusy } from "../state/busy";
import { UNIT_SYSTEMS, type UnitSystem } from "../units/units";
import { beamDesignOf, caseOf, crackedBars, resultLabel } from "../scene/buildResultsScene";
import { cachedStepTable } from "./stepTables";
import { fmt } from "../scene/format";
import { viewName } from "../scene/view";
import { selectionCount, useStore, type Selection } from "../state/store";

/** The selection in the status bar: joints and frames, links and areas when there are any; "1 frame", "2 frames". */
export function selectionText(sel: Selection): string {
  const parts = [tn("status.joints", sel.nodes.length), tn("status.frames", sel.frames.length)];
  if (sel.links.length) parts.push(tn("status.links", sel.links.length));
  if (sel.areas.length) parts.push(tn("status.areas", sel.areas.length));
  return t("status.selected", { list: parts.join(", ") });
}

export function StatusBar() {
  const model = useStore((s) => s.model);
  const hover = useStore((s) => s.hover);
  const tool = useStore((s) => s.tool);
  const view = useStore((s) => s.view);
  const results = useStore((s) => s.results);
  const caseId = useStore((s) => s.display.caseId);
  const display = useStore((s) => s.display);
  const selection = useStore((s) => s.selection);
  const allStories = useStore((s) => s.allStories);
  const cursor = useCursor((c) => c.p);
  const snapped = useCursor((c) => c.snapped);
  // Snapped to a joint of the deformed shape: its own coordinates.
  const joint = useCursor((c) => c.joint);
  const at = snapped && joint ? joint : cursor;
  const slowRun = useSlowRun();
  const U = useUnits();

  // How to use a drawing tool; selecting needs no words.
  let info = tool === "select" ? "" : t(`status.hint.${tool}` as Key);
  const measureStart = useStore((s) => s.measureStart);
  if (tool === "measure" && measureStart && cursor) {
    const d = Math.hypot(cursor[0] - measureStart[0], cursor[1] - measureStart[1], cursor[2] - measureStart[2]);
    info = t("measure.live", { d: U.fmt(d, "distance"), unit: U.label("distance") });
  }
  if (hover?.kind === "node") {
    const n = nodeById(model, hover.id);
    if (n) {
      info = t("status.joint", { id: n.id, x: U.fmt(n.x, "distance"), y: U.fmt(n.y, "distance"), z: U.fmt(n.z, "distance") });
      const d = results && caseOf(results, caseId)?.displacements.find((x) => x.node === n.id);
      if (d) {
        const [tr, rot] = [(v: number) => U.fmt(v, "displacement"), (v: number) => U.fmt(v, "rotation")];
        const shownCase = caseOf(results, caseId)!;
        info += `   ${resultLabel(shownCase, model, cachedStepTable(results, shownCase.id))}: UX ${tr(d.ux)}  UY ${tr(d.uy)}  UZ ${tr(d.uz)} ${U.label("displacement")}  RX ${rot(d.rx)}  RY ${rot(d.ry)}  RZ ${rot(d.rz)} rad`;
      }
    }
  } else if (hover?.kind === "frame") {
    const e = model.frames.find((x) => x.id === hover.id);
    if (e)
      info = t("status.frame", {
        kind: t(typeName(objectTypes(model).frames.get(e.id) ?? "brace", "frame")) + (e.type === "truss" ? t("ex.truss") : ""),
        id: e.id,
        i: e.nodes[0],
        j: e.nodes[1],
        length: U.fmt(memberLength(model, e.id), "distance"),
        unit: U.label("distance"),
        section: e.section || t("obj.noSection"),
      });
    // The cracked view's bars of beams: the frame's designed bars, and why it cannot be designed.
    const bars = e && results && display.mode === "cracked" && display.crackedShow !== "factors" && crackedBars(results, display.crackedOf) === "beams" ? beamDesignOf(results, e.id) : null;
    if (bars) {
      const us = U.system === "US";
      const area = (v: number) => fmt(v * (us ? 1 / 0.0254 ** 2 : 1e6), 0, 4);
      info += `   ${t("status.beamBars", { top: area(bars.top), bottom: area(bars.bottom), unit: us ? "in²" : "mm²" })}`;
      if (bars.failed) info += `   ${t("status.beamFailed", { why: bars.failed })}`;
    }
  } else if (hover?.kind === "area") {
    const a = model.areas.find((x) => x.id === hover.id);
    if (a) {
      info = t("status.area", { kind: t(typeName(objectTypes(model).areas.get(a.id) ?? "wall", "area")), id: a.id, joints: a.nodes.join(", "), section: a.section || t("obj.noSection") });
      // Shell forces: the corners of an area analysed as one element, or the range over its mesh elements.
      const shownCase = results && display.mode === "shells" ? caseOf(results, caseId) : undefined;
      const shs = shownCase?.shells?.filter((x) => x.area === a.id) ?? [];
      const comp = display.shellComponent;
      const sq = shellQuantity(comp);
      const th = shownCase ? stageShellThickness(model, results, shownCase, a.id, cachedStepTable(results, shownCase.id)) : NaN;
      if (shs.length === 1) {
        const vals = shs[0].corners.map((c) => ({ node: c.node, v: shellValue(c, comp, th) }));
        if (vals.every((x) => Number.isFinite(x.v))) {
          info += `   ${comp}: ${vals.map((c) => `${c.node} ${U.fmt(c.v, sq)}`).join(", ")} ${U.label(sq)}`;
        }
      } else if (shs.length > 1) {
        const all = shs.flatMap((s) => s.corners.map((c) => ({ at: `${s.element} ${c.node}`, v: shellValue(c, comp, th) }))).filter((x) => Number.isFinite(x.v));
        if (all.length) {
          const hi = all.reduce((p, q) => (q.v > p.v ? q : p));
          const lo = all.reduce((p, q) => (q.v < p.v ? q : p));
          info += `   ${comp}: ${t("status.meshRange", { n: shs.length, max: U.fmt(hi.v, sq), maxAt: hi.at, min: U.fmt(lo.v, sq), minAt: lo.at })} ${U.label(sq)}`;
        }
      }
    }
  } else if (hover?.kind === "link") {
    const l = model.links.find((x) => x.id === hover.id);
    if (l) info = t("status.link", { id: l.id, i: l.nodes[0], j: l.nodes[1], length: U.fmt(linkLength(model, l.id), "distance"), unit: U.label("distance") });
  }
  const sel = selectionCount(selection);
  const hidden = useStore((s) => selectionCount(s.hidden));
  const running = useStore((s) => s.running);
  const tasks = useBusy((b) => b.tasks);
  const last = tasks[tasks.length - 1];
  const work = running ? t("status.busy.running") : last ? (last.text ?? t(busyKey(last.kind))) : "";
  // The units and decimals of the loads or results shown.
  const showResults = results !== null && display.mode !== "model";
  const quantities: Quantity[] = showResults
    ? display.mode === "forces"
      ? [frameQuantity(display.component)]
      : display.mode === "shells"
        ? [shellQuantity(display.shellComponent)]
        : display.mode === "reactions" || display.mode === "lateral"
          ? ["force", "moment"]
          : ["displacement"]
    : display.loadsPattern !== null
      ? ["force", "forcePerLength", "forcePerArea"]
      : [];
  const shown = quantities.length > 0;
  return (
    <div className="statusbar">
      <span className="status-info">{info}</span>
      {slowRun && backend.canStop && (
        <button className="status-cell status-button" onClick={() => backend.stop()} title={t("status.stopTitle")}>
          {t("status.stop")}
        </button>
      )}
      {sel > 0 && (
        <span className="status-cell">
          {selectionText(selection)}
        </span>
      )}
      {hidden > 0 && (
        <button className="status-cell status-button" onClick={() => useStore.getState().showAll()} title={t("status.showAllTitle")}>
          {t("status.hidden", { n: hidden })}
        </button>
      )}
      {work && <span className="status-cell status-busy">{work}</span>}
      <span className="status-cell">{viewName(model, view)}</span>
      <span className="status-cell coords">
        {at ? `${snapped ? "◎ " : ""}X ${U.fmt(at[0], "distance", 0, 7)}  Y ${U.fmt(at[1], "distance", 0, 7)}  Z ${U.fmt(at[2], "distance", 0, 7)} ${U.label("distance")}` : " "}
      </span>
      {shown && (
        <span className="status-cell" title={t("status.unitsShownTitle")}>
          {[...new Set(quantities.map((q) => U.label(q)))].join(", ")}
        </span>
      )}
      {shown && (
        <select
          className="status-cell status-units"
          aria-label={t("status.decimals")}
          title={t("status.decimalsTitle")}
          value={display.decimals === null ? "auto" : String(display.decimals)}
          onChange={(e) => useStore.getState().setDisplay({ decimals: e.target.value === "auto" ? null : Number(e.target.value) })}
        >
          <option value="auto">{t("status.decimalsAuto")}</option>
          {[0, 1, 2, 3, 4].map((d) => (
            <option key={d} value={String(d)}>
              {t("status.decimalsN", { n: d })}
            </option>
          ))}
        </select>
      )}
      <select
        className="status-cell status-units"
        aria-label={t("status.stories")}
        title={t("status.storiesTitle")}
        value={allStories ? "all" : "one"}
        onChange={(e) => useStore.getState().setAllStories(e.target.value === "all")}
      >
        <option value="one">{t("status.storiesOne")}</option>
        <option value="all">{t("status.storiesAll")}</option>
      </select>
      <select
        className="status-cell status-units"
        aria-label={t("units.label")}
        title={t("units.title", { system: U.system })}
        value={U.system}
        onChange={(e) => runCommand("settings.units", { system: e.target.value as UnitSystem })}
      >
        {UNIT_SYSTEMS.map((s) => (
          <option key={s} value={s} title={t(`units.${s}` as Key)}>
            {s}
          </option>
        ))}
      </select>
      {isDemo && (
        <button className="status-cell status-button" onClick={() => useStore.getState().openDialog("welcome")} title={t("status.demoTitle")}>
          {t("status.demo")}
        </button>
      )}
    </div>
  );
}

/** True while a run has taken longer than half a second (short runs do not flash the Stop button). */
function useSlowRun() {
  const running = useStore((s) => s.running);
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!running) {
      setSlow(false);
      return;
    }
    const timer = setTimeout(() => setSlow(true), 500);
    return () => clearTimeout(timer);
  }, [running]);
  return slow;
}
