// The pushover fields of a nonlinear static case (the format:
// docs/MODEL_FORMAT.md, `load_cases[].nonlinear`): how the load is applied (the whole load, or displacement
// control of a joint's direction or a monitor to a target, monitored or conjugate) and the steps it saves.

import { useState } from "react";

import { t } from "../../i18n";
import { MONITOR_DOFS, isControlMonitor, monitorKind } from "../../model/monitors";
import type { CaseControl, LoadCase, Model, MonitorDof, SaveSteps } from "../../model/types";
import { useUnits } from "../../units/useUnits";
import { NumberField, parseNumber } from "../Dialog";

type ControlType = "load" | CaseControl["type"];

/** The fields as typed. */
export interface PushoverState {
  type: ControlType;
  by: "joint" | "monitor";
  joint: string;
  dof: MonitorDof;
  monitor: string;
  target: string;
  saveOn: boolean;
  minSteps: string;
  maxSteps: string;
  positiveOnly: boolean;
}

/** The monitors a case can be controlled by: a joint displacement, generalized displacement, or wall fiber strain. */
export const controlMonitors = (m: Model) => (m.monitors ?? []).filter(isControlMonitor).map((x) => x.id);

/** Target quantity for the controlled DOF/monitor: strain for fiber monitors, rotation for R*, else displacement. */
function targetQuantity(m: Model, s: PushoverState): "displacement" | "rotation" | "strain" {
  if (s.by === "joint") return s.dof.startsWith("R") ? "rotation" : "displacement";
  const mon = (m.monitors ?? []).find((x) => x.id === s.monitor);
  if (!mon) return "displacement";
  if (monitorKind(mon) === "fiber") return "strain";
  if (mon.dof?.startsWith("R") || (!!mon.terms?.length && mon.terms.every((x) => x.dof.startsWith("R")))) return "rotation";
  return "displacement";
}

/** Pure initialiser for pushover fields (shared with round-trip tests). */
export function initialPushoverState(
  model: Model,
  c: LoadCase | undefined,
  showUnit: (value: number, q: "displacement" | "rotation" | "strain") => string,
): PushoverState {
  const control = c?.nonlinear?.control;
  const save = c?.nonlinear?.save;
  const s: PushoverState = {
    type: control?.type ?? "load",
    by: control?.monitor !== undefined ? "monitor" : "joint",
    joint: control?.joint ?? "",
    dof: control?.dof ?? "UX",
    monitor: control?.monitor ?? controlMonitors(model)[0] ?? "",
    target: "",
    saveOn: !!save,
    minSteps: String(save?.min_steps ?? 10),
    maxSteps: String(save?.max_steps ?? 100),
    positiveOnly: !!save?.positive_only,
  };
  s.target = control ? showUnit(control.target, targetQuantity(model, s)) : "";
  return s;
}

/** The pushover fields' state for a case (its own, or the defaults of a new one). */
export function usePushoverState(model: Model, c: LoadCase | undefined) {
  const U = useUnits();
  return useState<PushoverState>(() => initialPushoverState(model, c, (v, q) => U.show(v, q)));
}

/**
 * The case's `control` and `save` from the fields (undefined: none), or the message of a field that is not a
 * number. The model's checks (joint and monitor names, step counts) are the command's.
 */
export function readPushover(model: Model, s: PushoverState, read: (text: string, q: "displacement" | "rotation" | "strain") => number | null): { control?: CaseControl; save?: SaveSteps } | string {
  const out: { control?: CaseControl; save?: SaveSteps } = {};
  if (s.type !== "load") {
    const target = read(s.target, targetQuantity(model, s));
    if (target === null) return t("lc.controlTargetNumber");
    out.control = s.by === "monitor" ? { type: s.type, monitor: s.monitor, target } : { type: s.type, joint: s.joint.trim(), dof: s.dof, target };
  }
  if (s.saveOn) {
    const [min, max] = [parseNumber(s.minSteps), parseNumber(s.maxSteps)];
    if (min === null || max === null) return t("dlg.enterNumbers");
    out.save = { min_steps: min, max_steps: max, ...(s.positiveOnly ? { positive_only: true } : {}) };
  }
  return out;
}

/** The fields in the nonlinear case form. */
export function PushoverFields({ model, state: s, setState }: { model: Model; state: PushoverState; setState(s: PushoverState): void }) {
  const U = useUnits();
  const put = (patch: Partial<PushoverState>) => setState({ ...s, ...patch });
  const monitors = controlMonitors(model);
  const quantity = targetQuantity(model, s);
  return (
    <>
      <label className="row">
        <span>{t("lc.control")}</span>
        <select aria-label={t("lc.control")} value={s.type} onChange={(e) => put({ type: e.target.value as ControlType })}>
          <option value="load">{t("lc.controlLoad")}</option>
          <option value="displacement">{t("lc.controlDisplacement")}</option>
          <option value="conjugate">{t("lc.controlConjugate")}</option>
        </select>
      </label>
      {s.type !== "load" && (
        <>
          <label className="row">
            <span>{t("lc.controlBy")}</span>
            <select aria-label={t("lc.controlBy")} value={s.by} onChange={(e) => put({ by: e.target.value as "joint" | "monitor" })}>
              <option value="joint">{t("lc.controlByJoint")}</option>
              <option value="monitor" disabled={!monitors.length && s.by !== "monitor"}>
                {t("lc.controlByMonitor")}
              </option>
            </select>
          </label>
          {s.by === "joint" ? (
            <div className="row">
              <NumberField label={t("lc.controlJoint")} value={s.joint} onChange={(v) => put({ joint: v })} width={90} />
              <label className="row">
                <span>{t("lc.controlDof")}</span>
                <select aria-label={t("lc.controlDof")} value={s.dof} onChange={(e) => put({ dof: e.target.value as MonitorDof })}>
                  {MONITOR_DOFS.map((d) => (
                    <option key={d}>{d}</option>
                  ))}
                </select>
              </label>
            </div>
          ) : (
            <label className="row">
              <span>{t("lc.controlMonitor")}</span>
              <select aria-label={t("lc.controlMonitor")} value={s.monitor} onChange={(e) => put({ monitor: e.target.value })}>
                {[...new Set([...monitors, ...(s.monitor ? [s.monitor] : [])])].map((x) => (
                  <option key={x}>{x}</option>
                ))}
              </select>
            </label>
          )}
          <NumberField label={t("lc.controlTarget")} value={s.target} onChange={(v) => put({ target: v })} unit={U.label(quantity)} width={90} />
          <p className="hint">{t(s.type === "conjugate" ? "lc.controlConjugateHint" : "lc.controlHint")}</p>
        </>
      )}
      <label className="check">
        <input type="checkbox" aria-label={t("lc.saveSteps")} checked={s.saveOn} onChange={(e) => put({ saveOn: e.target.checked })} /> {t("lc.saveSteps")}
      </label>
      {s.saveOn && (
        <div className="row">
          <NumberField label={t("lc.minSteps")} value={s.minSteps} onChange={(v) => put({ minSteps: v })} width={60} />
          <NumberField label={t("lc.maxSteps")} value={s.maxSteps} onChange={(v) => put({ maxSteps: v })} width={60} />
          <label className="check">
            <input type="checkbox" aria-label={t("lc.positiveOnly")} checked={s.positiveOnly} onChange={(e) => put({ positiveOnly: e.target.checked })} /> {t("lc.positiveOnly")}
          </label>
        </div>
      )}
      <p className="hint">{t(s.saveOn || s.type !== "load" ? "lc.saveHint" : "lc.saveEndHint")}</p>
    </>
  );
}
