// The frame diagram window's values (model/frameDiagram.ts): values along the frame straight between output stations
// (the first row at a jump), Show Max's largest and least with their places, the loads the shear diagram stands for
// with the end forces, and the deflection relative to the frame's minimum, its ends or the story's minimum.

import { describe, expect, it } from "vitest";

import { clampLocation, equivalentLoads, extremes, relativeDeflection, valueAt } from "../model/frameDiagram";

// A 6 m simply supported beam, 2 up, 4 kN/m down (q2 = -4) and a 10 kN point load down at 2 m.
// V2 = -dM3/dx... on the +1 face: V2(x) = -(R_I) + 4x (+10 past 2 m) with R_I = 12 + 10 * 4 / 6.
const RI = 12 + (10 * 4) / 6;
const xs = [0, 1, 2, 2, 3, 4, 5, 6];
const V = xs.map((x, i) => -RI + 4 * x + (i >= 3 ? 10 : 0));
const M = xs.map((x, i) => RI * x - 2 * x * x - (i >= 3 ? 10 * (x - 2) : 0));

describe("values along the frame", () => {
  it("are straight between output stations, the stations' own at them", () => {
    expect(valueAt(xs, V, 0.5)).toBeCloseTo(-RI + 2);
    expect(valueAt(xs, V, 4)).toBeCloseTo(V[5]);
    expect(valueAt(xs, M, 2.5)).toBeCloseTo((M[3] + M[4]) / 2);
  });
  it("at a jump: the value just before it; outside the stations: the nearer end's", () => {
    expect(valueAt(xs, V, 2)).toBeCloseTo(-RI + 8);
    expect(valueAt(xs, V, 2.0001)).toBeCloseTo(-RI + 18, 3);
    expect(valueAt(xs, V, -1)).toBe(V[0]);
    expect(valueAt(xs, V, 7)).toBe(V[7]);
    expect(valueAt([], [], 1)).toBe(0);
  });
  it("the location cursor stays on the clear part", () => {
    expect(clampLocation([0.3, 5.7], 0)).toBe(0.3);
    expect(clampLocation([0.3, 5.7], 9)).toBe(5.7);
    expect(clampLocation([0.3, 5.7], 2)).toBe(2);
    expect(clampLocation([0.3, 5.7], NaN)).toBe(0.3);
  });
});

describe("Show Max", () => {
  it("gives the largest and the least value with where each is", () => {
    const e = extremes(xs, M);
    expect(e.max.x).toBe(2);
    expect(e.max.v).toBeCloseTo(RI * 2 - 8);
    expect(e.min).toEqual({ v: 0, x: 0 });
    expect(extremes(xs, V).max.x).toBe(6);
  });
});

describe("the equivalent loads", () => {
  it("are the shear's steps: the distributed load, the point load, and the end forces that hold the frame", () => {
    const L = equivalentLoads(xs, V, M);
    // One block over the whole length (the same load on both sides of the point load).
    expect(L.blocks.length).toBe(1);
    expect(L.blocks[0]).toMatchObject({ x0: 0, x1: 6 });
    expect(L.blocks[0].w).toBeCloseTo(-4);
    expect(L.points.length).toBe(1);
    expect(L.points[0].x).toBe(2);
    expect(L.points[0].p).toBeCloseTo(-10);
    // The supports push up: RI at I, the rest at J; no end moments on a simple beam.
    expect(L.ends.shearI).toBeCloseTo(RI);
    expect(L.ends.shearJ).toBeCloseTo(24 + 10 - RI);
    expect(L.ends.momentI).toBeCloseTo(0);
    expect(L.ends.momentJ).toBeCloseTo(0);
    // Balance: the loads and the end forces add up to nothing.
    const total = L.blocks.reduce((s, b) => s + b.w * (b.x1 - b.x0), 0) + L.points.reduce((s, p) => s + p.p, 0);
    expect(total + L.ends.shearI + L.ends.shearJ).toBeCloseTo(0);
  });
  it("none on a frame with constant shear (end loads only)", () => {
    const L = equivalentLoads([0, 3], [5, 5], [0, 15]);
    expect(L.blocks).toEqual([]);
    expect(L.points).toEqual([]);
    expect(L.ends).toEqual({ shearI: -5, shearJ: 5, momentI: -0, momentJ: 15 });
  });
});

describe("the deflection's reference", () => {
  const x = [0, 1, 2, 3, 4];
  const d = [1, 3, 4, 3, 2];
  it("absolute: as it is", () => {
    expect(relativeDeflection(x, d, "absolute")).toEqual(d);
  });
  it("relative to the frame's minimum: its least value is nought", () => {
    expect(relativeDeflection(x, d, "frameMin")).toEqual([0, 2, 3, 2, 1]);
  });
  it("relative to the beam's ends: the straight line between the ends taken off", () => {
    const r = relativeDeflection(x, d, "ends");
    expect(r[0]).toBeCloseTo(0);
    expect(r[4]).toBeCloseTo(0);
    expect(r[2]).toBeCloseTo(4 - 1.5);
  });
  it("relative to the story's minimum: the least of the story's joints taken off", () => {
    expect(relativeDeflection(x, d, "storyMin", 0.5)).toEqual([0.5, 2.5, 3.5, 2.5, 1.5]);
  });
});
