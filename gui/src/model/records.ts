// Record files in the app: the reading rule of the engine's loader
// (`engine/src/records.rs`, `read_numbers`), so the form can show a file's values before it is saved and the
// browser build, which has no files beside the model, keeps them inside. Header lines left out, then every number
// in reading order, separated by spaces, tabs, commas or line ends; `count` stops early; time-value columns read
// pairs whose times never go back.

import { message, type Text } from "./messages";
import type { SineWave, TimeFunction } from "./types";

/** A record file's numbers, or why they cannot be read. */
export function readNumbers(text: string, skip: number, count: number | undefined, columns: TimeFunction["columns"]): number[] | { error: Text } {
  const per = columns === "time-value" ? 2 : 1;
  const most = count === undefined ? undefined : count * per;
  const out: number[] = [];
  const lines = text.split(/\r\n|\n|\r/);
  for (let k = skip; k < lines.length; k++) {
    for (const token of lines[k].split(/[\s,]+/).filter((x) => x)) {
      if (most !== undefined && out.length >= most) return out;
      // As Rust's f64 parse: a decimal number with an optional exponent (also "inf" and "NaN", refused below).
      const v = /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(token) ? Number(token) : /^[+-]?(inf|infinity|nan)$/i.test(token) ? NaN : undefined;
      if (v === undefined) return { error: message("rec.notNumber", { line: k + 1, token }) };
      if (!Number.isFinite(v)) return { error: message("rec.notFinite", { line: k + 1, token }) };
      out.push(v);
    }
  }
  if (!out.length) return { error: message("rec.noNumbers") };
  if (out.length % per) return { error: message("rec.oddPairs") };
  return out;
}

/**
 * The function with a record file's text read into its copy (`values`, or `points` for time-value columns), as the
 * loader reads it; or why not (the function is then left as it was).
 */
export function withRecord(f: TimeFunction, text: string): TimeFunction | { error: Text } {
  const n = readNumbers(text, f.skip ?? 0, f.count, f.columns);
  if (!Array.isArray(n)) return n;
  const { values: _v, points: _p, ...rest } = f;
  if (f.columns === "time-value") {
    const points: [number, number][] = [];
    for (let i = 0; i < n.length; i += 2) points.push([n[i], n[i + 1]]);
    if (points.some((p, i) => i > 0 && p[0] < points[i - 1][0])) return { error: message("rec.timesBack") };
    return { ...rest, points };
  }
  return { ...rest, values: n };
}

/** A sine wave's fields, its missing ones at their defaults (the solver's). */
export function sineFields(s: SineWave) {
  return {
    period: s.period ?? 0.5,
    amplitude: s.amplitude ?? 1,
    cycles: s.cycles ?? 10,
    steps_per_cycle: s.steps_per_cycle ?? 16,
    phase: s.phase ?? 0,
    ramp_cycles: s.ramp_cycles ?? 0,
    start: s.start ?? 0,
  };
}

/**
 * A sine wave's samples, as the solver makes them (`Sine::points`): start + j period / n for j = 0, 1, ... to the
 * end start + cycles period (the last sample there when cycles n is not whole), the value at phase 2 pi j / n.
 */
export function sinePoints(s: SineWave): [number, number][] {
  const f = sineFields(s);
  const n = f.steps_per_cycle;
  const steps = f.cycles * n;
  const whole = Math.max(1, Math.ceil(steps - 1e-9));
  const phase = (f.phase * Math.PI) / 180;
  const value = (j: number) => {
    const ramp = f.ramp_cycles > 0 ? Math.min(j / (f.ramp_cycles * n), 1) : 1;
    return f.amplitude * ramp * Math.sin((2 * Math.PI * j) / n + phase);
  };
  const out: [number, number][] = [];
  for (let k = 0; k <= whole; k++) {
    const j = Math.min(k, steps);
    out.push([f.start + (j * f.period) / n, value(j)]);
  }
  return out;
}

/** A function's points (time, value) as it is defined or last read (none: a record file not read and no copy). */
export function functionPoints(f: TimeFunction): [number, number][] {
  if (f.sine) return sinePoints(f.sine);
  if (f.points?.length) return f.points;
  if (f.values?.length) return f.values.map((v, i) => [i * (f.dt ?? 0), v]);
  return [];
}

/** Whether a function names a record file and has no values to run with (not found and no copy). */
export const missingRecord = (f: TimeFunction) => f.file !== undefined && !f.values?.length && !f.points?.length;
