// New model quick templates: a structure made on the new model's grid and stories in one go (File > New Model).
// Blank (no grid lines), Grid Only, Steel Deck, Staggered Truss, Flat Slab, Flat Slab with Perimeter Beams, Waffle
// Slab, Two-Way or Ribbed Slab. Joints, members and areas are named and given their defaults as when drawn.

import { storedOrder, drawnAreaDefaults } from "./areaOps";
import { drawOrderReversed } from "./geometry";
import { AREA_NAME, FRAME_NAME, compositeMaterial, drawnFrameDefaults, drawnNodeDefaults, nextNumber, upsertSection } from "./ops";
import { iSection, rectangle, type SectionProps } from "./sections";
import type { Area, Frame, Id, Model, ModelNode, Release, SectionShape, Vec3 } from "./types";

export const TEMPLATES = ["blank", "grid", "steelDeck", "staggeredTruss", "flatSlab", "flatSlabBeams", "waffle", "twoWay"] as const;
export type TemplateKind = (typeof TEMPLATES)[number];

/** Templates with a window of their own (the others need none). */
export const hasOptions = (k: TemplateKind) => k !== "blank" && k !== "grid";

export interface TemplateOptions {
  /** Floor edges past the outer grid lines (m): left (low X), right, bottom (low Y), top. */
  overhang: { left: number; right: number; bottom: number; top: number };
  /** Sections: columns, beams (on the grid lines), secondary beams or ribs, and the floor's area section. */
  column: Id;
  beam: Id;
  secondary: Id;
  floor: Id;
  /** Secondary beams (steel deck) or ribs (waffle: both ways; ribbed: one way): their direction, and their most
   * spacing or their number per bay. */
  secondaryOn: boolean;
  secondaryDir: "X" | "Y";
  secondaryBy: "spacing" | "number";
  secondarySpacing: number;
  secondaryNumber: number;
  /** Moment frames: none (every beam pinned at both ends), the perimeter's beams, or every beam on a grid line. */
  momentFrame: "none" | "perimeter" | "intersecting";
  /** Area loads on the floors: additional dead and live (kN/m², downward) in these patterns. */
  deadPattern: Id;
  dead: number;
  livePattern: Id;
  live: number;
  /** Supports at the base joints. */
  restraint: "none" | "pinned" | "fixed";
  /** The floors' diaphragm: rigid, semi-rigid or none. */
  diaphragm: "rigid" | "semi" | "none";
}

/** A template's defaults in a model (its sections as the template window first shows them). */
export function defaultOptions(m: Model, kind: TemplateKind): TemplateOptions {
  const steel = kind === "steelDeck" || kind === "staggeredTruss";
  const has = (id: Id) => m.sections.some((s) => s.id === id);
  const hasArea = (id: Id) => m.area_sections.some((s) => s.id === id);
  return {
    overhang: { left: 0.15, right: 0.15, bottom: 0.15, top: 0.15 },
    column: has(steel ? "SteelCol" : "ConcCol") ? (steel ? "SteelCol" : "ConcCol") : (m.sections[0]?.id ?? ""),
    beam: has(steel ? "SteelBm" : "ConcBm") ? (steel ? "SteelBm" : "ConcBm") : (m.sections[0]?.id ?? ""),
    secondary: has(steel ? "SteelBm" : "ConcRib") ? (steel ? "SteelBm" : "ConcRib") : (m.sections[0]?.id ?? ""),
    floor: steel && hasArea("Deck1") ? "Deck1" : hasArea("Slab1") ? "Slab1" : (m.area_sections[0]?.id ?? ""),
    secondaryOn: kind === "steelDeck" || kind === "waffle",
    secondaryDir: "X",
    secondaryBy: kind === "waffle" ? "number" : "spacing",
    secondarySpacing: 3,
    secondaryNumber: kind === "waffle" ? 5 : 2,
    momentFrame: steel ? "intersecting" : "intersecting",
    deadPattern: m.load_patterns.find((p) => p.type === "dead")?.id ?? m.load_patterns[0]?.id ?? "",
    dead: 0,
    livePattern: m.load_patterns.find((p) => p.type === "live")?.id ?? m.load_patterns[0]?.id ?? "",
    live: 0,
    restraint: "pinned",
    diaphragm: "rigid",
  };
}

/** Builds objects into a model it owns (no copy per object), naming them and giving them their drawn defaults. */
class Builder {
  private nodeAt = new Map<string, Id>();
  private nodeNo: number;
  private frameNo: number;
  private areaNo: number;
  constructor(readonly m: Model) {
    for (const n of m.nodes) this.nodeAt.set(key([n.x, n.y, n.z]), n.id);
    this.nodeNo = nextNumber(m.nodes.map((n) => n.id), "");
    this.frameNo = nextNumber(m.frames.map((e) => e.id), FRAME_NAME);
    this.areaNo = nextNumber(m.areas.map((a) => a.id), AREA_NAME);
  }
  node(p: Vec3): Id {
    const c = p.map((v) => Math.round(v * 1e9) / 1e9) as Vec3;
    const k = key(c);
    const found = this.nodeAt.get(k);
    if (found) return found;
    const id = String(this.nodeNo++);
    const n: ModelNode = { id, x: c[0], y: c[1], z: c[2], ...drawnNodeDefaults(this.m, c) };
    this.m.nodes.push(n);
    this.nodeAt.set(k, id);
    return id;
  }
  frame(a: Vec3, b: Vec3, section: Id, material: Id, release?: Release[]): Id {
    const na = this.node(a);
    const nb = this.node(b);
    const sec = this.m.sections.find((s) => s.id === section);
    if (!sec) throw new Error(`no section ${section}`);
    const reversed = drawOrderReversed(a, b);
    const id = FRAME_NAME + this.frameNo++;
    const f: Frame = {
      id,
      type: "frame",
      nodes: reversed ? [nb, na] : [na, nb],
      material: compositeMaterial(this.m, section) ?? material,
      section,
      ...drawnFrameDefaults(this.m, a, b),
    };
    if (release?.length) f.releases = { i: [...release], j: [...release] };
    this.m.frames.push(f);
    return id;
  }
  area(corners: Vec3[], section: Id): Id {
    const nodes = corners.map((p) => this.node(p));
    const id = AREA_NAME + this.areaNo++;
    const a: Area = { id, nodes: storedOrder(this.m, nodes), section, ...drawnAreaDefaults(this.m, corners) };
    this.m.areas.push(a);
    return id;
  }
}

const key = (p: Vec3) => p.map((v) => Math.round(v * 1e6)).join(",");

/** Cut points between a and b: `n` parts. */
function cuts(a: number, b: number, n: number): number[] {
  return Array.from({ length: n + 1 }, (_, i) => a + ((b - a) * i) / n);
}

/** The model with the template's structure on its grid and stories (`m` is the new model; it is not changed). */
export function applyTemplate(m: Model, kind: TemplateKind, o: TemplateOptions): Model {
  const model: Model = structuredClone(m);
  const g = model.gui!.grid!;
  if (kind === "blank") {
    g.x = [];
    g.y = [];
    return model;
  }
  if (kind === "grid") return model;
  const xs = g.x.map((l) => l.coord);
  const ys = g.y.map((l) => l.coord);
  const zs = g.stories.map((s) => s.z);
  if (xs.length < 2 || ys.length < 2 || zs.length < 2) return model;
  const b = new Builder(model);
  const [x0, x1] = [xs[0], xs[xs.length - 1]];
  const [y0, y1] = [ys[0], ys[ys.length - 1]];
  const pinned: Release[] = ["M2", "M3"];
  const steel = kind === "steelDeck" || kind === "staggeredTruss";
  const mat = model.materials.find((x) => x.type === (steel ? "steel" : "concrete"))?.id ?? model.materials[0].id;
  const onPerimeter = (a: Vec3, c: Vec3) =>
    (Math.abs(a[0] - c[0]) < 1e-9 && (Math.abs(a[0] - x0) < 1e-9 || Math.abs(a[0] - x1) < 1e-9)) ||
    (Math.abs(a[1] - c[1]) < 1e-9 && (Math.abs(a[1] - y0) < 1e-9 || Math.abs(a[1] - y1) < 1e-9));
  const beamRelease = (a: Vec3, c: Vec3): Release[] | undefined => {
    if (!steel) return undefined;
    if (o.momentFrame === "intersecting") return undefined;
    if (o.momentFrame === "perimeter" && onPerimeter(a, c)) return undefined;
    return pinned;
  };

  // Columns at every grid crossing, story by story.
  for (let k = 1; k < zs.length; k++) for (const x of xs) for (const y of ys) b.frame([x, y, zs[k - 1]], [x, y, zs[k]], o.column, mat);

  for (let k = 1; k < zs.length; k++) {
    const z = zs[k];
    // Beams on the grid lines (each bay), or on the perimeter only (flat slab with perimeter beams).
    const beams = kind === "steelDeck" || kind === "twoWay" || kind === "staggeredTruss" ? "all" : kind === "flatSlabBeams" ? "perimeter" : "none";
    if (beams !== "none") {
      for (const y of ys)
        for (let i = 1; i < xs.length; i++) {
          const a: Vec3 = [xs[i - 1], y, z];
          const c: Vec3 = [xs[i], y, z];
          if (beams === "all" || onPerimeter(a, c)) b.frame(a, c, o.beam, mat, beamRelease(a, c));
        }
      for (const x of xs)
        for (let j = 1; j < ys.length; j++) {
          const a: Vec3 = [x, ys[j - 1], z];
          const c: Vec3 = [x, ys[j], z];
          if (beams === "all" || onPerimeter(a, c)) b.frame(a, c, o.beam, mat, beamRelease(a, c));
        }
    }
    // Secondary beams (steel deck) or ribs (waffle: both ways; ribbed two-way slab: one way) in every bay.
    const ribs = kind === "waffle" ? ["X", "Y"] : (kind === "steelDeck" || kind === "twoWay") && o.secondaryOn ? [o.secondaryDir] : [];
    for (let i = 1; i < xs.length; i++)
      for (let j = 1; j < ys.length; j++) {
        for (const dir of ribs) {
          // Beams along `dir`, spaced across the bay.
          const [lo, hi] = dir === "X" ? [ys[j - 1], ys[j]] : [xs[i - 1], xs[i]];
          const n = o.secondaryBy === "number" ? Math.max(1, Math.round(o.secondaryNumber) + 1) : Math.max(1, Math.ceil((hi - lo) / Math.max(o.secondarySpacing, 1e-3) - 1e-9));
          for (const c of cuts(lo, hi, n).slice(1, -1)) {
            const a: Vec3 = dir === "X" ? [xs[i - 1], c, z] : [c, ys[j - 1], z];
            const e: Vec3 = dir === "X" ? [xs[i], c, z] : [c, ys[j], z];
            b.frame(a, e, o.secondary, mat, steel ? pinned : undefined);
          }
        }
      }
    // Floors: one area per bay, the outer bays reaching over the edges by the overhangs.
    const ex = (i: number) => (i === 0 ? xs[0] - o.overhang.left : i === xs.length - 1 ? xs[i] + o.overhang.right : xs[i]);
    const ey = (j: number) => (j === 0 ? ys[0] - o.overhang.bottom : j === ys.length - 1 ? ys[j] + o.overhang.top : ys[j]);
    for (let i = 1; i < xs.length; i++)
      for (let j = 1; j < ys.length; j++)
        b.area(
          [
            [ex(i - 1), ey(j - 1), z],
            [ex(i), ey(j - 1), z],
            [ex(i), ey(j), z],
            [ex(i - 1), ey(j), z],
          ],
          o.floor,
        );
  }

  // Staggered trusses: in the frames along Y (each X line), a story-deep truss across the whole width on
  // alternate stories, shifted by one story on the next frame line; its chords are the floor beams.
  if (kind === "staggeredTruss") {
    xs.forEach((x, i) => {
      for (let k = 1; k < zs.length; k++) {
        if ((i + k) % 2 !== 0) continue;
        const [zb, zt] = [zs[k - 1], zs[k]];
        if (k - 1 === 0) continue; // no truss below the first floor
        for (let j = 1; j < ys.length; j++) {
          // A vertical at each grid line, a diagonal in each panel, sloping towards the middle.
          const up = ys[j - 1] + ys[j] < y0 + y1;
          b.frame(up ? [x, ys[j - 1], zb] : [x, ys[j - 1], zt], up ? [x, ys[j], zt] : [x, ys[j], zb], o.secondary, mat, pinned);
        }
      }
    });
  }

  // Supports at the base.
  if (o.restraint !== "none") {
    const fixed = o.restraint === "fixed";
    for (const x of xs)
      for (const y of ys) {
        const id = b.node([x, y, zs[0]]);
        model.supports = model.supports.filter((s) => s.node !== id);
        model.supports.push({ node: id, fix: fixed ? "fixed" : "pinned" });
      }
  }

  // The floors' diaphragm.
  const floors = new Set(model.areas.map((a) => a.id));
  if (o.diaphragm === "none") {
    for (const a of model.areas) if (floors.has(a.id)) delete a.diaphragm;
    for (const n of model.nodes) delete n.diaphragm;
  } else {
    const d = model.diaphragms?.[0];
    if (d) {
      if (o.diaphragm === "rigid") delete d.semi_rigid;
      else d.semi_rigid = true;
    }
  }

  // Area loads: additional dead and live on every floor, downward.
  const load = (pattern: Id, q: number) => {
    const p = model.load_patterns.find((x) => x.id === pattern);
    if (!p || !q) return;
    for (const a of model.areas) p.area_loads.push({ area: a.id, dir: "Z", q: -q });
  };
  load(o.deadPattern, o.dead);
  load(o.livePattern, o.live);
  return model;
}

/** The template sections a new model gets when a template needs them (each only if the model has no section of
 * that name): steel columns and beams (I shapes), concrete columns, beams and ribs (rectangles). */
export function withTemplateSections(m: Model): Model {
  let model = m;
  const add = (id: Id, sec: SectionProps & { depth: number; width: number }, shape: SectionShape) => {
    if (!model.sections.some((s) => s.id === id)) model = upsertSection(model, null, { id, ...sec }, shape);
  };
  add("SteelCol", { ...iSection(0.35, 0.35, 0.02, 0.012), depth: 0.35, width: 0.35 }, { shape: "i", depth: 0.35, flangeWidth: 0.35, flangeThickness: 0.02, webThickness: 0.012 });
  add("SteelBm", { ...iSection(0.45, 0.2, 0.014, 0.009), depth: 0.45, width: 0.2 }, { shape: "i", depth: 0.45, flangeWidth: 0.2, flangeThickness: 0.014, webThickness: 0.009 });
  add("ConcCol", { ...rectangle(0.5, 0.5), depth: 0.5, width: 0.5 }, { shape: "rectangle", depth: 0.5, width: 0.5 });
  add("ConcBm", { ...rectangle(0.6, 0.3), depth: 0.6, width: 0.3 }, { shape: "rectangle", depth: 0.6, width: 0.3 });
  add("ConcRib", { ...rectangle(0.3, 0.15), depth: 0.3, width: 0.15 }, { shape: "rectangle", depth: 0.3, width: 0.15 });
  return model;
}
