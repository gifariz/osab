// A sine wave's samples in the app (the plot, the history grid) are the solver's (`Sine::points`, its test
// `a_sine_waves_samples` in solver/src/cases/history/function.rs): the same cases, the same numbers.
import { describe, expect, it } from "vitest";

import { checkTimeFunction } from "./ops/time";
import { functionPoints, sinePoints } from "./records";
import { functionGrid } from "./timeHistory";

const close = (a: number, b: number) => expect(Math.abs(a - b)).toBeLessThanOrEqual(1e-12 * (1 + Math.abs(b)));

describe("a sine wave's samples", () => {
  it("start, end and a quarter period", () => {
    const p = sinePoints({ period: 0.4, amplitude: 2, cycles: 2, steps_per_cycle: 8, start: 0.3 });
    expect(p.length).toBe(17);
    expect(p[0]).toEqual([0.3, 0]);
    close(p[2][0], 0.4);
    close(p[2][1], 2);
    close(p[16][0], 1.1);
    expect(Math.abs(p[16][1])).toBeLessThan(1e-14);
    const g = functionGrid({ id: "S", sine: { period: 0.4, amplitude: 2, cycles: 2, steps_per_cycle: 8, start: 0.3 } })!;
    close(g.step, 0.05);
    close(g.length, 1.1);
  });
  it("a phase of 90 degrees starts at the amplitude", () => {
    const p = sinePoints({ phase: 90, cycles: 1, steps_per_cycle: 8 });
    close(p[0][1], 1);
    close(p[8][1], 1);
  });
  it("a ramp over the first cycle", () => {
    const p = sinePoints({ amplitude: 4, cycles: 2, steps_per_cycle: 8, ramp_cycles: 1 });
    close(p[2][1], 1);
    close(p[10][1], 4);
  });
  it("a fraction of a cycle ends with a shorter step", () => {
    const p = sinePoints({ period: 1, cycles: 1.3, steps_per_cycle: 8 });
    expect(p.length).toBe(12);
    close(p[11][0], 1.3);
    close(p[11][1], Math.sin(2 * Math.PI * 1.3));
  });
  it("missing fields take the defaults (period 0.5, 10 cycles, 16 steps)", () => {
    const p = functionPoints({ id: "S", sine: {} });
    expect(p.length).toBe(161);
    close(p[160][0], 5);
  });
  it("the checks are the solver's", () => {
    expect(() => checkTimeFunction({ id: "S", sine: { period: 0.5 } })).not.toThrow();
    expect(() => checkTimeFunction({ id: "S", sine: { period: 0 } })).toThrow();
    expect(() => checkTimeFunction({ id: "S", sine: { steps_per_cycle: 6 } })).toThrow();
    expect(() => checkTimeFunction({ id: "S", sine: { ramp_cycles: -1 } })).toThrow();
    expect(() => checkTimeFunction({ id: "S", sine: {}, values: [1, 2], dt: 0.1 })).toThrow();
  });
});
