// Merge Frames: chains of frames in a straight line with the same assignments become one frame; Divide Frames
// undone.

import { describe, expect, it } from "vitest";

import { divideFrames } from "./frameEdit";
import { mergeFrames } from "./frameMerge";
import { newModel } from "./ops";
import type { Frame, Model } from "./types";

/** A model of the new-model grid with these joints and frames (M1, M2, ... unless named). */
function model(nodes: [string, number, number, number][], frames: Partial<Frame>[]): Model {
  const m = newModel({ xSpacings: [6, 6], ySpacings: [6], storyHeights: [4] });
  m.nodes = nodes.map(([id, x, y, z]) => ({ id, x, y, z }));
  m.frames = frames.map((f, k) => ({ id: `M${k + 1}`, type: "frame", material: "Concrete", section: "FSEC1", nodes: ["1", "2"], ...f }) as Frame);
  return m;
}
const nodesOf = (m: Model) => m.frames.map((f) => f.nodes);
/** A line of joints 1, 2, 3, ... at x = 0, 3, 6, ... (y = 0, z = 4) and frames between them. */
const line = (n: number, extra: (k: number) => Partial<Frame> = () => ({})) =>
  model(
    Array.from({ length: n + 1 }, (_, k) => [String(k + 1), 3 * k, 0, 4] as [string, number, number, number]),
    Array.from({ length: n }, (_, k) => ({ nodes: [String(k + 1), String(k + 2)] as [string, string], ...extra(k) })),
  );

describe("Merge Frames", () => {
  it("undoes Divide Frames: the frame, its assignments and its loads as they were, the joints between gone", () => {
    const m = model(
      [["1", 0, 0, 0], ["2", 0, 0, 4], ["3", 9, 0, 4], ["4", 9, 0, 0]],
      [
        { nodes: ["1", "2"] },
        {
          nodes: ["2", "3"],
          label: "B1",
          angle: 15,
          end_offsets: { i: 0.3, j: 0.4 },
          rigid_zone: 0.5,
          releases: { i: ["T"], j: ["M3"] },
          modifiers: { I33: 0.5 },
          insertion: { point: 8, offset_i: [0, -0.2, 0], offset_j: [0, -0.1, 0.05], transform: true },
          spandrel: "S1",
        },
        { nodes: ["4", "3"] },
      ],
    );
    m.groups = [{ id: "G", frames: ["M2"], nodes: ["2"] }];
    m.load_patterns[0].frame_loads = [
      { type: "uniform", frame: "M1", dir: "X", w: 1 },
      { type: "uniform", frame: "M2", dir: "Z", w: -10, from: 1, to: 6 },
      { type: "uniform", frame: "M2", dir: "2", w: -3 },
      { type: "trapezoidal", frame: "M2", dir: "Z", w1: -2, w2: -8, from: 0.5, to: 8 },
      { type: "trapezoidal", frame: "M2", dir: "Z", w1: 0, w2: -9 },
      { type: "point", frame: "M2", dir: "Z", p: -20, at: 4.5 },
      { type: "point", frame: "M2", dir: "X", p: 5, at: 3 },
    ];
    const d = divideFrames(m, ["M2"], { kind: "count", n: 3 });
    expect(d.model.frames).toHaveLength(5);
    const r = mergeFrames(d.model, d.ids);
    expect(r.merged).toBe(1);
    expect(r.ids).toEqual(["M7"]);
    const back = r.model.frames.map((f) => (f.id === "M7" ? { ...f, id: "M2" } : f));
    expect(back).toEqual(m.frames);
    expect(r.model.nodes).toEqual(m.nodes);
    const loads = r.model.load_patterns[0].frame_loads.map((l) => (l.frame === "M7" ? { ...l, frame: "M2" } : l));
    expect(loads).toEqual([
      { type: "uniform", frame: "M1", dir: "X", w: 1 },
      { type: "uniform", frame: "M2", dir: "Z", w: -10, from: 1, to: 6 },
      { type: "uniform", frame: "M2", dir: "2", w: -3 },
      { type: "trapezoidal", frame: "M2", dir: "Z", w1: -2, w2: -8, from: 0.5, to: 8 },
      { type: "trapezoidal", frame: "M2", dir: "Z", w1: 0, w2: -9 },
      { type: "point", frame: "M2", dir: "Z", p: -20, at: 4.5 },
      { type: "point", frame: "M2", dir: "X", p: 5, at: 3 },
    ]);
    expect(r.model.groups).toEqual([{ id: "G", frames: ["M7"], nodes: ["2"] }]);
  });

  it("makes one frame of each chain in the selection", () => {
    // Two lines: joints 1-2-3 along y = 0 and 4-5-6 along y = 6.
    const m = model(
      [["1", 0, 0, 4], ["2", 3, 0, 4], ["3", 6, 0, 4], ["4", 0, 6, 4], ["5", 3, 6, 4], ["6", 6, 6, 4]],
      [{ nodes: ["1", "2"] }, { nodes: ["2", "3"] }, { nodes: ["4", "5"] }, { nodes: ["5", "6"] }],
    );
    const r = mergeFrames(m, ["M1", "M2", "M3", "M4"]);
    expect(r.merged).toBe(2);
    expect(nodesOf(r.model)).toEqual([
      ["1", "3"],
      ["4", "6"],
    ]);
    expect(r.model.nodes.map((n) => n.id)).toEqual(["1", "3", "4", "6"]);
  });

  it("joins frames in a line within 1 mm, not frames at an angle", () => {
    const m = model([["1", 0, 0, 4], ["2", 3, 0.0005, 4], ["3", 6, 0, 4], ["4", 9, 0.5, 4]], [{ nodes: ["1", "2"] }, { nodes: ["2", "3"] }, { nodes: ["3", "4"] }]);
    const r = mergeFrames(m, ["M1", "M2", "M3"]);
    expect(nodesOf(r.model)).toEqual([
      ["1", "3"],
      ["3", "4"],
    ]);
  });

  it("leaves a chain as it is when the frames differ or a release, given offset or turned frame stands between them", () => {
    const cases: [string, (k: number) => Partial<Frame>][] = [
      ["another section", (k) => (k === 1 ? { section: "" , material: ""} : {})],
      ["another angle", (k) => (k === 1 ? { angle: 90 } : {})],
      ["other modifiers", (k) => (k === 1 ? { modifiers: { I22: 0.35 } } : {})],
      ["a release at the joint", (k) => (k === 0 ? { releases: { j: ["M3"] } } : {})],
      ["a given offset at the joint", (k) => (k === 1 ? { end_offsets: { i: 0.2, j: 0 } } : {})],
      ["automatic offsets on one only", (k) => (k === 1 ? { end_offsets: "auto" } : {})],
      ["another insertion point", (k) => (k === 1 ? { insertion: { point: 8 } } : {})],
      ["modifiers of other values", (k) => ({ modifiers: k === 1 ? { I22: 0.35 } : { I33: 0.5 } })],
      ["insertion points both given, not the same", (k) => ({ insertion: { point: k === 1 ? 8 : 10 } })],
      ["another pier label", (k) => (k === 1 ? { pier: "P1" } : {})],
    ];
    for (const [why, extra] of cases) {
      const m = line(2, extra);
      const r = mergeFrames(m, ["M1", "M2"]);
      expect([why, r.merged]).toEqual([why, 0]);
      expect(r.model).toBe(m);
    }
    // The defaults written out count as the defaults.
    expect(mergeFrames(line(2, (k) => (k === 1 ? { angle: 0, in_mesh: true, cracking: false, modifiers: { I33: 1 } } : {})), ["M1", "M2"]).merged).toBe(1);
    // The same values in another order are the same.
    expect(mergeFrames(line(2, (k) => ({ modifiers: k === 1 ? { I22: 0.35, I33: 0.5 } : { I33: 0.5, I22: 0.35 } })), ["M1", "M2"]).merged).toBe(1);
    // A frame drawn the other way (end j at the joint) is not joined.
    const turned = line(2, (k) => (k === 1 ? { nodes: ["3", "2"] } : {}));
    expect(mergeFrames(turned, ["M1", "M2"]).merged).toBe(0);
    // Releases at the chain's own ends stay.
    const ends = mergeFrames(line(3, (k) => (k === 0 ? { releases: { i: ["M3"] } } : k === 2 ? { releases: { j: ["M2", "M3"] } } : {})), ["M1", "M2", "M3"]);
    expect(ends.model.frames).toEqual([expect.objectContaining({ nodes: ["1", "4"], releases: { i: ["M3"], j: ["M2", "M3"] } })]);
    // So do given end offsets at the chain's own ends, whichever frame has them.
    for (const [a, b, want] of [
      [undefined, { i: 0, j: 0.3 }, { i: 0, j: 0.3 }],
      [{ i: 0.2, j: 0 }, undefined, { i: 0.2, j: 0 }],
      [{ i: 0.2, j: 0 }, { i: 0, j: 0.3 }, { i: 0.2, j: 0.3 }],
    ] as const) {
      const r = mergeFrames(line(2, (k) => (k === 0 ? (a ? { end_offsets: { ...a } } : {}) : b ? { end_offsets: { ...b } } : {})), ["M1", "M2"]);
      expect(r.model.frames).toEqual([expect.objectContaining({ nodes: ["1", "3"], end_offsets: want })]);
    }
  });

  it("keeps a joint between merged frames with something else at it, deletes a free one", () => {
    // Joints 2, 3, 4 between: 2 has a column below it, 3 a joint load, 4 nothing; 5 nothing but special.
    const m = line(5);
    m.nodes.push({ id: "9", x: 3, y: 0, z: 0 });
    m.frames.push({ id: "M9", type: "frame", nodes: ["9", "2"], material: "Concrete", section: "FSEC1" });
    m.load_patterns[0].node_loads = [{ node: "3", fz: -5 }];
    m.nodes.find((n) => n.id === "5")!.special = true;
    m.supports = [{ node: "9", fix: "fixed" }];
    const r = mergeFrames(m, ["M1", "M2", "M3", "M4", "M5"]);
    expect(r.merged).toBe(1);
    expect(r.model.frames.map((f) => [f.id, f.nodes])).toEqual([
      ["M10", ["1", "6"]],
      ["M9", ["9", "2"]],
    ]);
    expect(r.model.nodes.map((n) => n.id)).toEqual(["1", "2", "3", "5", "6", "9"]);
  });

  it("joins a line through a joint where a third selected frame meets it, and leaves that frame", () => {
    const m = model(
      [["1", 0, 0, 4], ["2", 3, 0, 4], ["3", 6, 0, 4], ["4", 3, 5, 4]],
      [{ nodes: ["1", "2"] }, { nodes: ["2", "3"] }, { nodes: ["2", "4"] }],
    );
    const r = mergeFrames(m, ["M1", "M2", "M3"]);
    expect(r.merged).toBe(1);
    expect(nodesOf(r.model)).toEqual([
      ["1", "3"],
      ["2", "4"],
    ]);
    expect(r.ids).toEqual(["M4", "M3"]);
  });

  it("does not make a frame that repeats one already there", () => {
    const m = line(2);
    m.frames.push({ id: "M3", type: "frame", nodes: ["1", "3"], material: "Concrete", section: "FSEC1" });
    expect(mergeFrames(m, ["M1", "M2"]).merged).toBe(0);
  });

  it("joins loads that meet with the same value; others stay apart at their places", () => {
    const m = line(3);
    m.load_patterns[1].frame_loads = [
      { type: "uniform", frame: "M1", dir: "Z", w: -5 },
      { type: "uniform", frame: "M2", dir: "Z", w: -5 },
      { type: "uniform", frame: "M3", dir: "Z", w: -4 },
      { type: "trapezoidal", frame: "M1", dir: "Z", w1: 0, w2: -3 },
      { type: "trapezoidal", frame: "M2", dir: "Z", w1: -3, w2: -3 },
      { type: "point", frame: "M3", dir: "Z", p: -2, at: 1 },
    ];
    const r = mergeFrames(m, ["M1", "M2", "M3"]);
    expect(r.model.load_patterns[1].frame_loads).toEqual([
      { type: "uniform", frame: "M4", dir: "Z", w: -5, from: 0, to: 6 },
      { type: "uniform", frame: "M4", dir: "Z", w: -4, from: 6, to: 9 },
      { type: "trapezoidal", frame: "M4", dir: "Z", w1: 0, w2: -3, from: 0, to: 3 },
      { type: "trapezoidal", frame: "M4", dir: "Z", w1: -3, w2: -3, from: 3, to: 6 },
      { type: "point", frame: "M4", dir: "Z", p: -2, at: 7 },
    ]);
  });

  it("does nothing with fewer than two frames in a line", () => {
    const m = line(1);
    expect(mergeFrames(m, ["M1"])).toEqual({ model: m, ids: ["M1"], merged: 0 });
  });
});

describe("Merge Frames on nonprismatic frames", () => {
  /** A 0.3 x 0.3 section at end i growing to 0.3 x 0.6 at end j. */
  function taper(m: Model): Model {
    m.sections.push(
      { id: "DEEP", A: 0.18, I22: 0.00135, I33: 0.0054, J: 0.0037, depth: 0.6, width: 0.3 },
      { id: "TAPER", A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments: [{ start: "FSEC1", end: "DEEP" }] } } as unknown as Model["sections"][number],
    );
    return m;
  }
  const beam = (offsets?: Frame["end_offsets"]) =>
    taper(model([["1", 0, 0, 4], ["2", 9, 0, 4]], [{ section: "TAPER", ...(offsets ? { end_offsets: offsets } : {}) }]));

  it.each([
    ["given end offsets", { i: 0.3, j: 0.4 }],
    ["no end offsets", undefined],
  ] as const)("the pieces of one divided frame (%s) merge back into the frame, with no part", (_name, offsets) => {
    const m = beam(offsets as Frame["end_offsets"]);
    const d = divideFrames(m, ["M1"], { kind: "count", n: 3 });
    const r = mergeFrames(d.model, d.ids);
    expect(r.merged).toBe(1);
    expect(r.model.frames.map((f) => ({ ...f, id: "M1" }))).toEqual(m.frames);
  });

  it("part of a chain gets the part of the variation its pieces carry", () => {
    const d = divideFrames(beam({ i: 0.3, j: 0.4 }), ["M1"], { kind: "count", n: 3 });
    const [a, b, c] = d.model.frames;
    const r = mergeFrames(d.model, [a.id, b.id]);
    expect(r.merged).toBe(1);
    expect(r.model.frames.find((f) => f.id === r.ids[0])!.nonprismatic_part).toEqual({ from: a.nonprismatic_part!.from, to: b.nonprismatic_part!.to, length: a.nonprismatic_part!.length });
    expect(r.model.frames.find((f) => f.id === c.id)!.nonprismatic_part).toEqual(c.nonprismatic_part);
  });

  it("frames whose parts do not join, or that each carry a whole variation, stay as they are", () => {
    // Two whole nonprismatic frames in a line: each has the whole variation, merged they would have one.
    const two = taper(line(2, () => ({ section: "TAPER" })));
    expect(mergeFrames(two, ["M1", "M2"]).merged).toBe(0);
    // Parts with a gap, of objects of other lengths, or running the other way.
    const parts = (p: Frame["nonprismatic_part"][]) => taper(line(2, (k) => ({ section: "TAPER", nonprismatic_part: p[k] })));
    expect(mergeFrames(parts([{ from: 0, to: 0.4, length: 6 }, { from: 0.5, to: 1, length: 6 }]), ["M1", "M2"]).merged).toBe(0);
    expect(mergeFrames(parts([{ from: 0, to: 0.5, length: 6 }, { from: 0.5, to: 1, length: 7 }]), ["M1", "M2"]).merged).toBe(0);
    expect(mergeFrames(parts([{ from: 0, to: 0.5, length: 6 }, { from: 0.5, to: 0, length: 6 }]), ["M1", "M2"]).merged).toBe(0);
    expect(mergeFrames(parts([{ from: 0, to: 0.5, length: 6 }, undefined]), ["M1", "M2"]).merged).toBe(0);
    // Parts that join make one frame: the whole object, so no part.
    const ok = mergeFrames(parts([{ from: 0, to: 0.5, length: 6 }, { from: 0.5, to: 1, length: 6 }]), ["M1", "M2"]);
    expect(ok.merged).toBe(1);
    expect(ok.model.frames[0].nonprismatic_part).toBeUndefined();
    // Backwards parts that join keep theirs (it runs backwards).
    const back = mergeFrames(parts([{ from: 1, to: 0.5, length: 6 }, { from: 0.5, to: 0, length: 6 }]), ["M1", "M2"]);
    expect(back.model.frames[0].nonprismatic_part).toEqual({ from: 1, to: 0, length: 6 });
  });
});
