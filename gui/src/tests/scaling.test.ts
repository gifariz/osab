// The scaling of a record set: the period grid, the target read between its points,
// the factors (each record matched, then the set; or the set alone) bringing the mean's lowest point in the range to
// the ratio, and the check line's lowest point, worked by hand on small spectra.

import { describe, expect, it } from "vitest";

import { check, meanSpectrum, periodGrid, scaleFactors, valueAt } from "../model/scaling";

describe("the period grid and the target", () => {
  it("spreads periods evenly in log, adds the range's ends, each once, sorted", () => {
    const g = periodGrid(0.01, 10, 4, [0.4, 1, 7.2]);
    expect(g).toEqual([0.01, 0.1, 0.4, 1, 7.2, 10]);
  });

  it("reads a spectrum function between its points and holds it beyond its ends", () => {
    const p: [number, number][] = [[0, 0.4], [0.1, 1], [0.5, 1], [1, 0.5]];
    expect(valueAt(p, 0.05)).toBeCloseTo(0.7, 12);
    expect(valueAt(p, 0.75)).toBeCloseTo(0.75, 12);
    expect(valueAt(p, 3)).toBe(0.5);
  });
});

describe("the factors and the check (by hand)", () => {
  // Periods 0.5, 1, 2 s; the range 0.5 to 2 s; the target 1 everywhere.
  const periods = [0.25, 0.5, 1, 2, 4];
  const target = [1, 1, 1, 1, 1];
  const range: [number, number] = [0.5, 2];
  // Record A is half the target in the range; record B a quarter at 1 s and the target elsewhere.
  const a = [9, 0.5, 0.5, 0.5, 9];
  const b = [9, 1, 0.25, 1, 9];

  it("one factor for the set: the mean's lowest point in the range brought to the ratio", () => {
    const f = scaleFactors([a, b], target, periods, range, 0.9, "set");
    // Mean at factor 1: 0.75, 0.375, 0.75 in the range; lowest 0.375 at 1 s; the set's factor 0.9 / 0.375 = 2.4.
    expect(f[0]).toBeCloseTo(2.4, 12);
    expect(f[1]).toBeCloseTo(2.4, 12);
    const c = check(meanSpectrum([a, b], f), target, periods, range, 0.9);
    expect(c.ok).toBe(true);
    expect(c.lowest).toBeCloseTo(0.9, 12);
    expect(c.at).toBe(1);
  });

  it("each record matched first (the geometric mean of target over record), then one for the set", () => {
    const f = scaleFactors([a, b], target, periods, range, 0.9, "each");
    // Own factors: A 2; B exp(mean(ln 1, ln 4, ln 1)) = 4^(1/3). Mean in range: (1 + 4^(1/3) b) / 2.
    const fb = Math.cbrt(4);
    const mean = [1, 2, 3].map((k) => (2 * a[k] + fb * b[k]) / 2);
    const set = 0.9 / Math.min(...mean);
    expect(f[0]).toBeCloseTo(2 * set, 12);
    expect(f[1]).toBeCloseTo(fb * set, 12);
    expect(check(meanSpectrum([a, b], f), target, periods, range, 0.9).lowest).toBeCloseTo(0.9, 12);
  });

  it("says when the set falls short, and where", () => {
    const c = check(meanSpectrum([a, b], [1, 1]), target, periods, range, 0.9);
    expect(c.ok).toBe(false);
    expect(c.lowest).toBeCloseTo(0.375, 12);
    expect(c.at).toBe(1);
  });
});
