// Shared solution-controls fieldset for nonlinear static and construction-stage load case forms.

import { t } from "../../i18n";
import { effectiveAreaHinges } from "../../model/hingeLibrary";
import type { LoadCase, Model, NonlinearIterations } from "../../model/types";
import { inputNumber } from "../../units/numbers";
import { NumberField, parseNumber } from "../Dialog";

/** Whether any wall in the model has an effective fiber-wall hinge (its own, else its section's; capacity-only entries do not count) or legacy `wall_reinforcement`. */
export function hasFiberWalls(
  m: Pick<Model, "area_sections" | "areas" | "hinge_properties" | "hinge_rules">,
): boolean {
  const secById = new Map((m.area_sections ?? []).map((s) => [s.id, s]));
  const fiberWallIds = new Set<string>();
  for (const p of m.hinge_properties ?? []) {
    if (p.type === "fiber-wall" && p.behaviour !== "capacity") fiberWallIds.add(p.id);
  }
  for (const r of m.hinge_rules ?? []) {
    if (r.type === "fiber-wall" && r.behaviour !== "capacity") fiberWallIds.add(r.id);
  }
  for (const a of m.areas ?? []) {
    const sec = secById.get(a.section);
    if (a.wall_reinforcement) return true;
    if (a.hinges === undefined && sec?.wall_reinforcement) return true;
    if (fiberWallIds.size > 0 && effectiveAreaHinges(a, sec).some((h) => fiberWallIds.has(h.property))) {
      return true;
    }
  }
  return false;
}

export interface NonlinearControlState {
  events: "" | "on" | "off";
  tolerance: string;
  iterConstant: string;
  iterNewton: string;
  iterStall: string;
}

/** Initial events setting: existing cases keep their value; missing `events` defaults to Off on fiber-wall models and On otherwise. */
export function initialNonlinearEvents(
  m: Pick<Model, "area_sections" | "areas" | "hinge_properties" | "hinge_rules">,
  loadCase?: LoadCase,
): "" | "on" | "off" {
  if (loadCase) {
    return loadCase.nonlinear?.events === "on" || loadCase.nonlinear?.events === "off" ? loadCase.nonlinear.events : "";
  }
  return hasFiberWalls(m) ? "off" : "";
}

export function initialNonlinearControlState(
  m: Pick<Model, "area_sections" | "areas" | "hinge_properties" | "hinge_rules">,
  loadCase?: LoadCase,
): NonlinearControlState {
  return {
    events: initialNonlinearEvents(m, loadCase),
    tolerance: loadCase?.nonlinear?.tolerance !== undefined ? inputNumber(loadCase.nonlinear.tolerance) : "",
    iterConstant: loadCase?.nonlinear?.iterations?.constant !== undefined ? String(loadCase.nonlinear.iterations.constant) : "",
    iterNewton: loadCase?.nonlinear?.iterations?.newton !== undefined ? String(loadCase.nonlinear.iterations.newton) : "",
    iterStall: loadCase?.nonlinear?.iterations?.stall !== undefined ? String(loadCase.nonlinear.iterations.stall) : "",
  };
}

export type ParsedNonlinearControl =
  | { ok: true; events?: "on" | "off"; tolerance?: number; iterations?: NonlinearIterations }
  | { ok: false; error: string };

/** Parses solution controls; empty fields produce `undefined` so Apply writes nothing for them. */
export function parseNonlinearControlState(s: NonlinearControlState): ParsedNonlinearControl {
  const tolVal = s.tolerance.trim() ? parseNumber(s.tolerance) : undefined;
  const ic = s.iterConstant.trim() ? parseNumber(s.iterConstant) : undefined;
  const inw = s.iterNewton.trim() ? parseNumber(s.iterNewton) : undefined;
  const ist = s.iterStall.trim() ? parseNumber(s.iterStall) : undefined;
  if (tolVal === null || ic === null || inw === null || ist === null) {
    return { ok: false, error: t("dlg.enterNumbers") };
  }
  const iterations: NonlinearIterations | undefined =
    ic !== undefined || inw !== undefined || ist !== undefined
      ? {
          ...(ic !== undefined ? { constant: ic } : {}),
          ...(inw !== undefined ? { newton: inw } : {}),
          ...(ist !== undefined ? { stall: ist } : {}),
        }
      : undefined;
  return {
    ok: true,
    ...(s.events ? { events: s.events } : {}),
    ...(tolVal !== undefined ? { tolerance: tolVal } : {}),
    ...(iterations ? { iterations } : {}),
  };
}

export function NonlinearSolutionControls({
  model,
  state,
  setState,
  extraHint,
  eventsDisabledReason,
}: {
  model: Model;
  state: NonlinearControlState;
  setState(next: NonlinearControlState): void;
  extraHint?: string;
  eventsDisabledReason?: string;
}) {
  return (
    <fieldset className="nl-group" aria-label={t("lc.solutionControl")}>
      <legend>{t("lc.solutionControl")}</legend>
      {extraHint && <p className="hint">{extraHint}</p>}
      <label className="row">
        <span>{t("lc.events")}</span>
        <select
          aria-label={t("lc.events")}
          value={state.events}
          disabled={Boolean(eventsDisabledReason)}
          title={eventsDisabledReason}
          onChange={(e) => setState({ ...state, events: e.target.value as "" | "on" | "off" })}
        >
          <option value="">{hasFiberWalls(model) ? t("lc.eventsDefaultOff") : t("lc.eventsDefaultOn")}</option>
          <option value="on">{t("lc.eventsOn")}</option>
          <option value="off">{t("lc.eventsOff")}</option>
        </select>
      </label>
      {eventsDisabledReason ? <p className="hint note">{eventsDisabledReason}</p> : <p className="hint">{t("lc.eventsHint")}</p>}
      <NumberField label={t("lc.nlTolerance")} value={state.tolerance} onChange={(v) => setState({ ...state, tolerance: v })} width={90} />
      <div className="row">
        <NumberField label={t("hc.iterConstant")} value={state.iterConstant} onChange={(v) => setState({ ...state, iterConstant: v })} width={60} />
        <NumberField label={t("hc.iterNewton")} value={state.iterNewton} onChange={(v) => setState({ ...state, iterNewton: v })} width={60} />
        <NumberField label={t("hc.iterStall")} value={state.iterStall} onChange={(v) => setState({ ...state, iterStall: v })} width={60} />
      </div>
    </fieldset>
  );
}
