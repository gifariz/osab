// Grid systems: the main grid (global X and Y lines, every story) and further systems, each with its own origin,
// rotation and story range, and general lines from (x1, y1) to (x2, y2). Lines are given in their system's own
// coordinates; these helpers put them in the model's.

import type { GeneralLine, Grid, GridLine, GridSystem, Vec3 } from "./types";

/** A grid bubble's diameter when the file gives none (model length, m). */
export const DEFAULT_BUBBLE = 1.25;

/** Initial grid spacing and general line end coordinates in metres. */
export const DEFAULT_GRID_SPACING = 6;

type Rows = { length: number };

/** Whether the main grid holds nothing beside further systems: no name and no lines, as an import leaves it when
 * every grid system of the file has its own origin or rotation. The grid window does not list it. */
export function mainUnused(g: { name?: string; x: Rows; y: Rows; general?: Rows; systems?: Rows }): boolean {
  return !g.name && !g.x.length && !g.y.length && !g.general?.length && !!g.systems?.length;
}

/** The main grid as a system (global axes, every story); without a name when it is not used. */
export function mainSystem(g: Grid): GridSystem {
  return { name: g.name ?? (mainUnused(g) ? "" : "G1"), x: g.x, y: g.y, ...(g.general?.length ? { general: g.general } : {}) };
}

/** Every grid system: the main grid first, then the others. */
export function allSystems(g: Grid): GridSystem[] {
  return [mainSystem(g), ...(g.systems ?? [])];
}

/**
 * Carry each range end by its original story name, clearing ends on deleted stories. `names` maps a story's
 * original name to its name now: a name missing from the map leaves the range end as it is (the story was not
 * touched); a name mapped to `undefined` means the story was deleted, so the range end is cleared.
 */
export function updateGridStoryRanges(systems: GridSystem[], names: ReadonlyMap<string, string | undefined>): GridSystem[] {
  return systems.map((s) => {
    const next = { ...s };
    for (const end of ["bottom", "top"] as const) {
      const name = s[end];
      if (name === undefined || !names.has(name)) continue;
      const edited = names.get(name);
      if (edited === undefined) delete next[end];
      else next[end] = edited;
    }
    return next;
  });
}

/** A point of a system (its own x, y) in the model's coordinates. */
export function toGlobal(s: GridSystem, x: number, y: number): [number, number] {
  const ox = s.x0 ?? 0;
  const oy = s.y0 ?? 0;
  const a = ((s.rotation ?? 0) * Math.PI) / 180;
  const c = Math.cos(a);
  const n = Math.sin(a);
  return [ox + c * x - n * y, oy + n * x + c * y];
}

/** Whether a system is drawn at height z: the main grid always; the others between their bottom and top stories. */
export function systemAt(g: Grid, s: GridSystem, z: number): boolean {
  if (!s.top && !s.bottom) return true;
  const level = (label: string | undefined, fallback: number) => g.stories.find((st) => st.label === label)?.z ?? fallback;
  const lo = level(s.bottom, -Infinity);
  const hi = level(s.top, Infinity);
  return z >= lo - 1e-9 && z <= hi + 1e-9;
}

/** A line to draw: its two ends in the model's X and Y, its name, and the end its bubble is at (null: none). */
export interface PlanLine {
  a: [number, number];
  b: [number, number];
  label: string;
  /** Where its bubble's centre is, past the chosen end. */
  bubble: [number, number] | null;
}

/** A system's shown lines in plan: X and Y lines across its extent plus `pad`, and its general lines. */
export function planLines(s: GridSystem, pad: number, bubble: number): PlanLine[] {
  const xs = s.x.filter((l) => l.visible !== false);
  const ys = s.y.filter((l) => l.visible !== false);
  const span = (lines: GridLine[]) => (lines.length ? [Math.min(...lines.map((l) => l.coord)), Math.max(...lines.map((l) => l.coord))] : [0, 0]);
  const [x0, x1] = span(s.x);
  const [y0, y1] = span(s.y);
  const out: PlanLine[] = [];
  const r = bubble / 2;
  for (const l of xs) {
    const end = (l.bubble ?? "end") === "end";
    const lo = y0 - pad;
    const hi = y1 + pad;
    out.push({ a: toGlobal(s, l.coord, lo), b: toGlobal(s, l.coord, hi), label: l.label, bubble: toGlobal(s, l.coord, end ? hi + r : lo - r) });
  }
  for (const l of ys) {
    const end = (l.bubble ?? "start") === "end";
    const lo = x0 - pad;
    const hi = x1 + pad;
    out.push({ a: toGlobal(s, lo, l.coord), b: toGlobal(s, hi, l.coord), label: l.label, bubble: toGlobal(s, end ? hi + r : lo - r, l.coord) });
  }
  for (const l of s.general ?? []) if (l.visible !== false) out.push(generalLine(s, l, r));
  return out;
}

/**
 * Where the segment a-b crosses the visible grid lines of the systems drawn at its middle height (each line a
 * vertical plane through it, unbounded): the parameters along it, 0 at a and 1 at b, strictly between. Used by
 * Divide Areas and Divide Frames.
 */
export function gridCrossings(g: Grid, a: Vec3, b: Vec3): number[] {
  const out: number[] = [];
  const z = (a[2] + b[2]) / 2;
  for (const sys of allSystems(g)) {
    if (!systemAt(g, sys, z)) continue;
    for (const line of planLines(sys, 0, 0)) {
      const d = [line.b[0] - line.a[0], line.b[1] - line.a[1]];
      const f = (q: Vec3) => d[0] * (q[1] - line.a[1]) - d[1] * (q[0] - line.a[0]);
      const fa = f(a);
      const fb = f(b);
      if (fa * fb < 0) out.push(fa / (fa - fb));
    }
  }
  return out;
}

/** A general line: from (x1, y1) to (x2, y2), its bubble past its start or its end. */
function generalLine(s: GridSystem, l: GeneralLine, r: number): PlanLine {
  const a = toGlobal(s, l.x1, l.y1);
  const b = toGlobal(s, l.x2, l.y2);
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
  const d: [number, number] = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
  const end = (l.bubble ?? "end") === "end";
  const at: [number, number] = end ? [b[0] + d[0] * r, b[1] + d[1] * r] : [a[0] - d[0] * r, a[1] - d[1] * r];
  return { a, b, label: l.label, bubble: at };
}

/** A system's snap points at height z: its shown X and Y lines' crossings and its general lines' ends. */
export function systemPoints(s: GridSystem): [number, number][] {
  const xs = s.x.filter((l) => l.visible !== false);
  const ys = s.y.filter((l) => l.visible !== false);
  const pts: [number, number][] = [];
  for (const x of xs) for (const y of ys) pts.push(toGlobal(s, x.coord, y.coord));
  for (const l of s.general ?? []) if (l.visible !== false) pts.push(toGlobal(s, l.x1, l.y1), toGlobal(s, l.x2, l.y2));
  return pts;
}
