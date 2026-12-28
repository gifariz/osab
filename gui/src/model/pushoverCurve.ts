// The pushover curve: one monitor's history against another's for each chosen
// case with steps; base shear against the roof's displacement by default. Pure: which monitors by default, the
// units of a monitor's values, and the curve's points (with y turned so the curve rises).

import { monitorKind } from "./monitors";
import type { Histories, Model, Monitor, Results, StepTable } from "./types";
import type { Quantity } from "../units/units";

/** Whether the step table's `time` column is in days (staged cases) or seconds (time history). */
export function stepTimeUnit(tables: (StepTable | null | undefined)[]): "days" | "seconds" {
  const present = tables.filter((tb): tb is StepTable => tb != null);
  return present.length > 0 && present.every((tb) => tb.coordinate === "stage") ? "days" : "seconds";
}

/** The ids of the cases with steps of these results, in the run's order. */
export function casesWithSteps(r: Results | null): string[] {
  const out: string[] = [];
  for (const c of r?.cases ?? []) if (c.steps && !out.includes(c.id)) out.push(c.id);
  return out;
}

/** The units of a monitor's values (null: a ratio without units, a story drift or a strain gauge). */
export function monitorQuantity(mon: Monitor): Quantity | null {
  const rot = (d: string | undefined) => !!d && d.startsWith("R");
  switch (monitorKind(mon)) {
    case "joint":
      if (mon.measure === "velocity") return rot(mon.dof) ? "angularVelocity" : "velocity";
      if (mon.measure === "acceleration") return rot(mon.dof) ? "angularAcceleration" : "acceleration";
      return rot(mon.dof) ? "rotation" : "displacement";
    case "terms":
      return mon.terms!.every((t) => rot(t.dof)) ? "rotation" : "displacement";
    case "base":
      return mon.base!.startsWith("F") ? "force" : "moment";
    case "fiber":
      return "strain";
    case "link":
    case "hinge": {
      const m = mon.measure!;
      if (m.startsWith("deformation.") || m.startsWith("plastic.")) return m.endsWith("U1") || m.endsWith("U2") || m.endsWith("U3") ? "displacement" : "rotation";
      return ["force.P", "force.V2", "force.V3"].includes(m) ? "force" : "moment";
    }
    default:
      return null;
  }
}

/**
 * The monitors drawn by default for cases `ids`: x the first case's control (its monitor, or a monitor of its
 * joint and direction), else the first joint displacement monitor; y the base reaction in x's direction (UX: FX),
 * else the first base reaction monitor. Null where the model has no such monitor.
 */
export function defaultAxes(m: Model, ids: string[]): { x: string | null; y: string | null } {
  const monitors = m.monitors ?? [];
  const control = ids.map((id) => m.load_cases.find((c) => c.id === id)?.nonlinear?.control).find((c) => c);
  let x: Monitor | undefined;
  if (control?.monitor !== undefined) x = monitors.find((mon) => mon.id === control.monitor);
  if (!x && control?.joint !== undefined) x = monitors.find((mon) => mon.joint === control.joint && mon.dof === control.dof && !mon.measure);
  x ??= monitors.find((mon) => monitorKind(mon) === "joint" && !mon.measure && mon.dof!.startsWith("U")) ?? monitors.find((mon) => monitorKind(mon) === "terms");
  const dir = x?.dof ?? x?.terms?.[0]?.dof;
  const along = dir && dir.startsWith("U") ? `F${dir[1]}` : undefined;
  const bases = monitors.filter((mon) => monitorKind(mon) === "base");
  const y = bases.find((mon) => mon.base === along) ?? bases[0];
  return { x: x?.id ?? null, y: y?.id ?? null };
}

/**
 * A case's curve from its histories of [x, y] (in that order): the points, and whether y was turned (its sign
 * changed) so that the curve rises where x grows: a base reaction resists the push, so it is of the other sign.
 */
export function curveOf(h: Histories, turn: boolean): { points: [number, number][]; turned: boolean } {
  const pts = h.rows.map((r) => [r[0], r[1]] as [number, number]);
  const far = (i: 0 | 1) => pts.reduce((best, p) => (Math.abs(p[i]) > Math.abs(best) ? p[i] : best), 0);
  const turned = turn && far(0) * far(1) < 0;
  return { points: turned ? pts.map(([a, b]) => [a, -b]) : pts, turned };
}
