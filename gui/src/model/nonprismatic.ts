// Where a nonprismatic frame's segments lie along it, for drawing it and for its automatic end offsets: the
// solver's rules (solver/src/prepare/frame_props.rs `nonprismatic_segments`, `nonprismatic_profile`, `section_dims_at`).

import type { Frame, Model, Nonprismatic, Section } from "./types";

/** A point of a nonprismatic variation: `t` of the way from section `a` to section `b`. */
export interface Blend {
  a: Section;
  b: Section;
  t: number;
}

/** A stretch of a frame, from `x0` to `x1` (distances from joint i), with the variation at its two ends. */
export interface Piece {
  x0: number;
  x1: number;
  at0: Blend;
  at1: Blend;
}

/**
 * The segments over a clear length `total`: absolute lengths as given (scaled down in proportion when they
 * exceed it), the rest shared by the variable ones (neither given: variable 1); without variable segments the
 * absolute ones fill it. Segments whose sections are missing are left out.
 */
export function segmentExtents(m: Model, np: Nonprismatic, total: number): { a: Section; b: Section; x0: number; x1: number }[] {
  const variable = (g: Nonprismatic["segments"][number]) => (g.length !== undefined ? null : (g.var_length ?? 1));
  const abs = np.segments.reduce((s, g) => s + (g.length ?? 0), 0);
  const vars = np.segments.reduce((s, g) => s + (variable(g) ?? 0), 0);
  const [absScale, left] = abs > total || (vars <= 0 && abs > 0) ? [total / abs, 0] : [1, total - abs];
  const out: { a: Section; b: Section; x0: number; x1: number }[] = [];
  let x = 0;
  for (const g of np.segments) {
    const v = variable(g);
    const len = v === null ? (g.length ?? 0) * absScale : vars > 0 ? (left * v) / vars : 0;
    const [a, b] = [m.sections.find((s) => s.id === g.start), m.sections.find((s) => s.id === g.end)];
    if (a && b) out.push({ a, b, x0: x, x1: x + len });
    x += len;
  }
  return out;
}

/**
 * A nonprismatic frame of length `l` with end offsets `off` as pieces along it: inside the offsets the
 * variation at that end (constant), between them its part of the object's variation (`nonprismatic_part`, the
 * whole one when it has none) over its clear length. Null for a prismatic frame.
 */
export function nonprismaticPieces(m: Model, f: Frame, l: number, off: [number, number] = [0, 0]): Piece[] | null {
  const np = m.sections.find((s) => s.id === f.section)?.nonprismatic;
  if (!np) return null;
  const clear = Math.max(l - off[0] - off[1], 0);
  const part = f.nonprismatic_part ?? { from: 0, to: 1, length: clear };
  const plen = part.length > 0 ? part.length : clear;
  const segs = segmentExtents(m, np, plen);
  if (!segs.length) return [];
  const at = (xi: number): Blend => {
    const s = segs.find((g) => xi <= g.x1 + 1e-12) ?? segs[segs.length - 1];
    const t = s.x1 > s.x0 ? Math.min(Math.max((xi - s.x0) / (s.x1 - s.x0), 0), 1) : xi < s.x0 ? 0 : 1;
    return { a: s.a, b: s.b, t };
  };
  const [xi0, xi1] = [part.from * plen, part.to * plen];
  const out: Piece[] = [];
  if (off[0] > 0) out.push({ x0: 0, x1: off[0], at0: at(xi0), at1: at(xi0) });
  if (clear > 0 && xi1 !== xi0) {
    const toX = (xi: number) => off[0] + ((xi - xi0) / (xi1 - xi0)) * clear;
    const [lo, hi] = [Math.min(xi0, xi1), Math.max(xi0, xi1)];
    const mid: Piece[] = [];
    for (const g of segs) {
      const [a, b] = [Math.max(g.x0, lo), Math.min(g.x1, hi)];
      if (!(b > a)) continue;
      const blend = (xi: number): Blend => ({ a: g.a, b: g.b, t: (xi - g.x0) / (g.x1 - g.x0) });
      const [xa, xb] = [toX(a), toX(b)];
      mid.push(xa <= xb ? { x0: xa, x1: xb, at0: blend(a), at1: blend(b) } : { x0: xb, x1: xa, at0: blend(b), at1: blend(a) });
    }
    out.push(...mid.sort((p, q) => p.x0 - q.x0));
  }
  if (off[1] > 0) out.push({ x0: l - off[1], x1: l, at0: at(xi1), at1: at(xi1) });
  return out;
}

/**
 * The depth and width of a frame's section at end 0 (joint i) or 1 (joint j): a nonprismatic section's first
 * segment's start section at i, its last segment's end section at j, a piece's ends on the line between them.
 */
export function sectionDimsAt(m: Model, f: Frame, end: 0 | 1): [number, number] {
  const sec = m.sections.find((s) => s.id === f.section);
  const dims = (s: Section | undefined): [number, number] => [s?.depth ?? 0, s?.width ?? 0];
  const np = sec?.nonprismatic;
  if (!np) return dims(sec);
  const first = m.sections.find((s) => s.id === np.segments[0]?.start);
  const last = m.sections.find((s) => s.id === np.segments[np.segments.length - 1]?.end);
  if (!first || !last) return [0, 0];
  const t = end === 0 ? (f.nonprismatic_part?.from ?? 0) : (f.nonprismatic_part?.to ?? 1);
  const [i, j] = [dims(first), dims(last)];
  return [i[0] + t * (j[0] - i[0]), i[1] + t * (j[1] - i[1])];
}
