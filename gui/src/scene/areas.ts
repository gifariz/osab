// Areas in the drawing data: faces and edges, area loads, extruded members and areas (View > Extrude),
// the deformed shape of areas and shell force contours.

import { setLoadsOf } from "../model/loadSets";
import { areaAxes, centroid, labelPoint, quadPoint, triangulate } from "../model/area";
import { add, localAxes, pos, scale, sub } from "../model/geometry";
import { frameCentroidOffsets } from "../model/insertion";
import { nonprismaticPieces, type Blend } from "../model/nonprismatic";
import { endOffsets } from "../model/offsets";
import { ShapeUtils, Vector2 } from "three";

import { sectionRects } from "../model/sections";
import { outlineFaces, sectionShape, shapeOutline, type P2 } from "../model/sectionShapes";
import type { CaseResult, Id, Model, ShellCorner, ShellResult, ShellView, Vec3 } from "../model/types";
import { modelUnits } from "../units/display";
import { areaOf, frameOf, nodeOf } from "./lookup";
import type { PickRef, SceneData, SceneMesh } from "./types";

/** Corners of each triangle of a face (a fan for a triangle or quad, ear clipping for a polygon). */
function faceCorners(p: Vec3[]): number[] {
  const out: number[] = [];
  if (p.length <= 4) {
    for (let i = 1; i + 1 < p.length; i++) out.push(0, i, i + 1);
    return out;
  }
  for (const tri of triangulate(p)) out.push(...tri);
  return out;
}

/** Triangles of a face (a fan for a triangle or quad, ear clipping for a polygon), flattened. */
export function faceTriangles(p: Vec3[]): number[] {
  return faceCorners(p).flatMap((k) => p[k]);
}

/** Corner coordinates of an area, or null when a joint is missing. */
export function areaCorners(m: Model, nodes: Id[]): Vec3[] | null {
  const pts: Vec3[] = [];
  for (const id of nodes) {
    const n = nodeOf(m, id);
    if (!n) return null;
    pts.push(pos(n));
  }
  return pts;
}

/**
 * Face and edges of an area; `motion`: each corner's displacement for mode animation; `skipEdge`: edges
 * already drawn (from corner k to the next).
 */
export function addAreaFace(scene: SceneData, p: Vec3[], color: string, opacity: number, edge: string, edgeWidth: number, dashed: boolean, pick: PickRef, motion?: Vec3[], skipEdge?: (k: number) => boolean) {
  const corners = faceCorners(p);
  scene.meshes.push({ positions: corners.flatMap((k) => p[k]), color, opacity, pick, ...(motion ? { motion: corners.flatMap((k) => motion[k]) } : {}) });
  for (let k = 0; k < p.length; k++) {
    if (skipEdge?.(k)) continue;
    const j = (k + 1) % p.length;
    scene.lines.push({ a: p[k], b: p[j], color: edge, width: edgeWidth, dashed, pick, ...(motion ? { motion: [motion[k], motion[j]] as [Vec3, Vec3] } : {}) });
  }
}

/**
 * Uniform area loads: the value with its unit and direction, written on the area (no arrows: arrows are
 * point and frame loads). An area with several loads in the pattern gets one line each.
 */
export function addAreaLoads(scene: SceneData, m: Model, patternId: Id, shown: (id: Id) => Vec3[] | null, decimals: number | null = null) {
  const c = m.load_patterns.find((x) => x.id === patternId);
  if (!c) return;
  const texts = new Map<Id, string[]>();
  const U = modelUnits(m);
  for (const l of c.area_loads) {
    const a = areaOf(m, l.area);
    if (!a || !shown(a.id) || l.q === 0) continue;
    texts.set(a.id, [...(texts.get(a.id) ?? []), `${U.num(l.q, "forcePerArea", decimals)} ${l.dir}`]);
  }
  // Load sets: their pressure in this pattern, downward (as the solver applies it), with the set's name.
  for (const l of setLoadsOf(m, patternId)) {
    if (!shown(l.area)) continue;
    texts.set(l.area, [...(texts.get(l.area) ?? []), `${U.num(-l.q, "forcePerArea", decimals)} Z (${l.set})`]);
  }
  for (const [id, lines] of texts) {
    const p = shown(id)!;
    // Off the area's centre, where its own label goes.
    const at = p.length === 3 ? add(scale(centroid(p), 0.7), scale(p[0], 0.3)) : p.length === 4 ? quadPoint(p, 0.5, 0.3) : labelPoint(p);
    scene.labels.push({ position: at, text: lines.join("\n"), className: "lbl-load" });
  }
}

// ---- Extruded view ----

/** A closed prism from its bottom and top polygons (same corner count, same order). */
function prismTriangles(bottom: Vec3[], top: Vec3[]): number[] {
  const n = bottom.length;
  const out = [...faceTriangles([...bottom].reverse()), ...faceTriangles(top)];
  for (let k = 0; k < n; k++) out.push(...faceTriangles([bottom[k], bottom[(k + 1) % n], top[(k + 1) % n], top[k]]));
  return out;
}

/** A section face: an outline with holes, in local 3 (h) and 2 (v) from the centroid. */
export type SectionFace = { outer: P2[]; holes: P2[][] };

/** A section's faces in local 3 (h) and 2 (v) from its centroid: its shape's outline, else rectangles. */
export function sectionFaces(m: Model, sec: Model["sections"][number]): SectionFace[] {
  const spec = sectionShape(m, sec);
  if (!spec) {
    return sectionRects(m, sec).map((r) => ({
      outer: [
        [r.z0, r.y0],
        [r.z1, r.y0],
        [r.z1, r.y1],
        [r.z0, r.y1],
      ],
      holes: [],
    }));
  }
  const { steel, fill } = shapeOutline(spec);
  const [c2, c3] = sec.centroid_offset ?? [0, 0];
  const shift = (p: P2[]) => p.map(([h, v]): P2 => [h - c3, v - c2]);
  return [...outlineFaces(steel.map(shift)), ...outlineFaces(fill.map(shift))];
}

/** The extent of faces along local 3 (h) and 2 (v), or undefined when they have no points. */
function facesBox(faces: SectionFace[]): { h: [number, number]; v: [number, number] } | undefined {
  const pts = faces.flatMap((f) => f.outer);
  if (!pts.length) return undefined;
  const span = (k: 0 | 1): [number, number] => [Math.min(...pts.map((q) => q[k])), Math.max(...pts.map((q) => q[k]))];
  return { h: span(0), v: span(1) };
}

/**
 * A nonprismatic variation's faces `t` of the way from section a's to section b's: point by point when their
 * outlines have the same points (two rectangles, two I-sections), else between the boxes around them.
 */
export function blendFaces(m: Model, bl: Blend): SectionFace[] {
  const [fa, fb] = [sectionFaces(m, bl.a), sectionFaces(m, bl.b)];
  const same =
    fa.length === fb.length &&
    fa.every((f, k) => f.outer.length === fb[k].outer.length && f.holes.length === fb[k].holes.length && f.holes.every((h, i) => h.length === fb[k].holes[i].length));
  const box = (faces: SectionFace[]): SectionFace[] => {
    const b = facesBox(faces);
    if (!b) return [];
    const [[h0, h1], [v0, v1]] = [b.h, b.v];
    return [
      {
        outer: [
          [h0, v0],
          [h1, v0],
          [h1, v1],
          [h0, v1],
        ],
        holes: [],
      },
    ];
  };
  const [pa, pb] = same ? [fa, fb] : [box(fa), box(fb)];
  // A section with nothing to draw (no area) at either end: the variation is not drawn.
  if (pa.length !== pb.length) return [];
  const lerp = (p: P2, q: P2): P2 => [p[0] + bl.t * (q[0] - p[0]), p[1] + bl.t * (q[1] - p[1])];
  return pa.map((f, k) => ({ outer: f.outer.map((p, i) => lerp(p, pb[k].outer[i])), holes: f.holes.map((h, i) => h.map((p, j) => lerp(p, pb[k].holes[i][j]))) }));
}

/**
 * A frame's faces at end 0 (joint i) or 1 (joint j): its section's, or a nonprismatic frame's variation at that
 * end (`off`: its end offsets).
 */
export function frameEndFaces(m: Model, f: Model["frames"][number], end: 0 | 1, off: [number, number]): SectionFace[] {
  const sec = m.sections.find((s) => s.id === f.section);
  const [a, b] = [nodeOf(m, f.nodes[0]), nodeOf(m, f.nodes[1])];
  if (!sec || !a || !b) return [];
  const pieces = nonprismaticPieces(m, f, Math.hypot(...sub(pos(b), pos(a))), off);
  if (!pieces) return sectionFaces(m, sec);
  if (!pieces.length) return [];
  return blendFaces(m, end === 0 ? pieces[0].at0 : pieces[pieces.length - 1].at1);
}

/** Triangles of a section face (an outline with holes), as indices into the outline then the holes. */
export function capTriangles(face: SectionFace): number[][] {
  const v = (p: P2[]) => p.map(([h, w]) => new Vector2(h, w));
  return ShapeUtils.triangulateShape(v(face.outer), face.holes.map(v));
}

/** A face swept from `f0` at `p0` to `f1` at `p1` (the same points, moved), with its two caps. */
function sweepFace(out: number[], f0: SectionFace, f1: SectionFace, p0: Vec3, p1: Vec3, ax2: Vec3, ax3: Vec3) {
  const at = (end: Vec3, [h, v]: P2) => add(end, add(scale(ax2, v), scale(ax3, h)));
  const [pts0, pts1] = [[f0.outer, ...f0.holes].flat(), [f1.outer, ...f1.holes].flat()];
  // Caps: the face at p0 (facing back) and at p1.
  for (const tri of capTriangles(f0)) {
    out.push(...at(p0, pts0[tri[0]]), ...at(p0, pts0[tri[2]]), ...at(p0, pts0[tri[1]]));
    out.push(...at(p1, pts1[tri[0]]), ...at(p1, pts1[tri[1]]), ...at(p1, pts1[tri[2]]));
  }
  // Sides: each ring of the outline swept along the member.
  const rings1 = [f1.outer, ...f1.holes];
  [f0.outer, ...f0.holes].forEach((ring, r) => {
    for (let k = 0; k < ring.length; k++) {
      const k1 = (k + 1) % ring.length;
      out.push(...faceTriangles([at(p0, ring[k]), at(p0, ring[k1]), at(p1, rings1[r][k1]), at(p1, rings1[r][k])]));
    }
  });
}

/**
 * The solid of a member: its section's faces (local 3 across, 2 up) swept from end i to end j. A nonprismatic
 * member is swept piece by piece along its variation (`off`: its end offsets; missing: worked out here).
 */
export function frameSolid(m: Model, frameId: Id, off?: [number, number]): number[] {
  const e = frameOf(m, frameId);
  const a = e && nodeOf(m, e.nodes[0]);
  const b = e && nodeOf(m, e.nodes[1]);
  const sec = e && m.sections.find((s) => s.id === e.section);
  if (!e || !a || !b || !sec) return [];
  const [, ax2, ax3] = localAxes(pos(a), pos(b), e.angle ?? 0);
  const out: number[] = [];
  if (sec.nonprismatic) {
    const l = Math.hypot(...sub(pos(b), pos(a)));
    const pieces = nonprismaticPieces(m, e, l, off ?? endOffsets(m).get(e.id) ?? [0, 0]) ?? [];
    if (!pieces.length || !(l > 0)) return [];
    // Its insertion point at each end on the box around the section there; the member straight between.
    const ci = frameCentroidOffsets(m, e, facesBox(blendFaces(m, pieces[0].at0)))[0];
    const cj = frameCentroidOffsets(m, e, facesBox(blendFaces(m, pieces[pieces.length - 1].at1)))[1];
    const [ei, ej] = [add(pos(a), ci), add(pos(b), cj)];
    const along = (x: number) => add(ei, scale(sub(ej, ei), x / l));
    for (const p of pieces) {
      const [f0, f1] = [blendFaces(m, p.at0), blendFaces(m, p.at1)];
      f0.forEach((face, k) => f1[k] && sweepFace(out, face, f1[k], along(p.x0), along(p.x1), ax2, ax3));
    }
    return out;
  }
  // Drawn at its insertion point: the section's centroid away from the joint line (a beam at its top), the
  // cardinal points on the box around the outline drawn.
  const faces = sectionFaces(m, sec);
  const [ci, cj] = frameCentroidOffsets(m, e, facesBox(faces));
  const [ei, ej] = [add(pos(a), ci), add(pos(b), cj)];
  for (const face of faces) sweepFace(out, face, face, ei, ej, ax2, ax3);
  return out;
}

/** The solid of an area: its face moved half the thickness each way along local 3. */
export function areaSolid(p: Vec3[], thickness: number): number[] {
  const n = scale(areaAxes(p)[2], thickness / 2);
  const bottom = p.map((q) => sub(q, n));
  const top = p.map((q) => add(q, n));
  return prismTriangles(bottom, top);
}

// ---- Results ----

/**
 * A shell contour value at a corner: a component, a principal value, the resultant shear, or a stress (with the
 * element's thickness `t`): at the top face (+3 side) σ = F / t − 6 M / t², at the bottom face F / t + 6 M / t² (a
 * positive moment stretches the bottom face), for 11, 22 and 12; their principal values and von Mises stress; the
 * average transverse shear stresses V13 / t and V23 / t. Without a thickness a stress is NaN.
 */
export function shellValue(c: ShellCorner, v: ShellView, t = NaN): number {
  const principal = (a: number, b: number, s: number, sign: 1 | -1) => (a + b) / 2 + sign * Math.hypot((a - b) / 2, s);
  if (v.startsWith("S")) {
    if (!(t > 0)) return NaN;
    const face = v.endsWith("T") ? -1 : 1;
    const s = (f: number, m: number) => f / t + (face * 6 * m) / (t * t);
    const [s11, s22, s12] = [s(c.F11, c.M11), s(c.F22, c.M22), s(c.F12, c.M12)];
    switch (v) {
      case "S13":
        return c.V13 / t;
      case "S23":
        return c.V23 / t;
      case "S11T":
      case "S11B":
        return s11;
      case "S22T":
      case "S22B":
        return s22;
      case "S12T":
      case "S12B":
        return s12;
      case "SMAXT":
      case "SMAXB":
        return principal(s11, s22, s12, 1);
      case "SMINT":
      case "SMINB":
        return principal(s11, s22, s12, -1);
      default:
        return Math.sqrt(s11 * s11 - s11 * s22 + s22 * s22 + 3 * s12 * s12);
    }
  }
  switch (v) {
    case "FMAX":
      return principal(c.F11, c.F22, c.F12, 1);
    case "FMIN":
      return principal(c.F11, c.F22, c.F12, -1);
    case "MMAX":
      return principal(c.M11, c.M22, c.M12, 1);
    case "MMIN":
      return principal(c.M11, c.M22, c.M12, -1);
    case "VMAX":
      return Math.hypot(c.V13, c.V23);
    default:
      return c[v as "F11" | "F22" | "F12" | "M11" | "M22" | "M12" | "V13" | "V23"];
  }
}

/** The contour colour ramp's stops, low to high: blue, cyan, green, yellow, red. */
/**
 * Contour colours, low to high: 15 colours in bands, the first for values below the range and the last for
 * values above it, the 13 between for equal steps of the range (magenta, red, orange, yellow, green, cyan, blue).
 */
export const CONTOUR_COLORS: readonly string[] = [
  "#bf00bf", "#e6006e", "#ff0000", "#ff4600", "#ff7d00", "#ffaa00", "#ffd200", "#ffff00",
  "#b4f000", "#3cd25a", "#3ce6aa", "#00e6e6", "#00b4ff", "#0064ff", "#0000ff",
];
/** Bands inside the range (the colours less the two outside it). */
export const CONTOUR_BANDS = CONTOUR_COLORS.length - 2;
/** The contour colours as r, g, b in 0..1. */
export const CONTOUR_RGB: readonly (readonly [number, number, number])[] = CONTOUR_COLORS.map(
  (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16) / 255) as unknown as readonly [number, number, number],
);
/** Values this close to the range's ends (as a fraction of it) count as inside. */
const EDGE = 1e-9;

/** Index in CONTOUR_COLORS of the band of t (the value's place in the range: 0 at its minimum, 1 at its maximum). */
export function contourBand(t: number): number {
  if (!Number.isFinite(t)) return 1 + Math.floor(CONTOUR_BANDS / 2);
  if (t < -EDGE) return 0;
  if (t > 1 + EDGE) return CONTOUR_COLORS.length - 1;
  return 1 + Math.min(CONTOUR_BANDS - 1, Math.max(0, Math.floor(t * CONTOUR_BANDS)));
}

/** Contour colour of t (0..1 inside the range; below 0 and above 1 take the colours outside it). */
export function rampColor(t: number): [number, number, number] {
  return [...CONTOUR_RGB[contourBand(t)]] as [number, number, number];
}

/** Values at each shell corner (per element, or averaged over the shells meeting at each joint). */
export function shellCornerValues(shells: ShellResult[], v: ShellView, averaged: boolean, thickness: (s: ShellResult) => number = () => NaN): Map<ShellResult, number[]> {
  const out = new Map<ShellResult, number[]>();
  for (const s of shells) {
    const t = thickness(s);
    out.set(s, s.corners.map((c) => shellValue(c, v, t)));
  }
  if (!averaged) return out;
  const sum = new Map<Id, [number, number]>();
  for (const [s, vals] of out) {
    s.corners.forEach((c, k) => {
      const acc = sum.get(c.node) ?? [0, 0];
      sum.set(c.node, [acc[0] + vals[k], acc[1] + 1]);
    });
  }
  for (const [s] of out) {
    out.set(
      s,
      s.corners.map((c) => {
        const [total, n] = sum.get(c.node)!;
        return total / n;
      }),
    );
  }
  return out;
}

/**
 * A smooth contour over an element from its corner values: bilinear over a quad, linear over a triangle
 * (like the elements' own fields). Two triangles per quad, one per triangle, with the colour-ramp positions
 * of the corners on every vertex (`contour`), so the colour is worked out per pixel; `colors` are the
 * corners' own colours.
 */
export function contourMesh(p: Vec3[], values: number[], min: number, max: number, pick: PickRef, motion?: Vec3[]): SceneMesh {
  const span = max - min;
  const t = values.map((v) => (span > 0 ? (v - min) / span : 0.5));
  const triangle = p.length === 3;
  const ramp = triangle ? [t[0], t[1], t[2], t[2]] : t.slice(0, 4);
  // Corner order and element coordinates (u, v) of each vertex.
  const corners = triangle ? [0, 1, 2] : [0, 1, 2, 0, 2, 3];
  const uvOf: [number, number][] = triangle ? [[0, 0], [1, 0], [0, 1]] : [[0, 0], [1, 0], [1, 1], [0, 1]];
  return {
    positions: corners.flatMap((k) => p[k]),
    colors: corners.flatMap((k) => rampColor(t[k])),
    color: "#ffffff",
    opacity: 1,
    pick,
    // Each corner's displacement drawn, for the animation (a deformed shape's contours).
    ...(motion ? { motion: corners.flatMap((k) => motion[k]) } : {}),
    contour: { uv: corners.flatMap((k) => uvOf[k]), ramp: corners.flatMap(() => ramp), triangle },
  };
}

/** Displaced corners of an area (k = display scale), or null when a joint has no result. */
export function deformedCorners(m: Model, c: CaseResult, nodes: Id[], k: number): Vec3[] | null {
  const p = areaCorners(m, nodes);
  if (!p) return null;
  const out: Vec3[] = [];
  for (let i = 0; i < nodes.length; i++) {
    const d = c.displacements.find((x) => x.node === nodes[i]);
    if (!d) return null;
    out.push(add(p[i], scale([d.ux, d.uy, d.uz], k)));
  }
  return out;
}

/** A shell element's thickness for its stresses: its area's section's (or `sectionOverride`; `null`: suppressed -> NaN). */
export function shellThickness(m: Model, area: Id, sectionOverride?: Id | null): number {
  if (sectionOverride === null) return NaN;
  const secId = sectionOverride !== undefined ? sectionOverride : areaOf(m, area)?.section;
  const sec = secId ? m.area_sections.find((x) => x.id === secId) : undefined;
  return sec?.thickness && sec.thickness > 0 ? sec.thickness : NaN;
}
