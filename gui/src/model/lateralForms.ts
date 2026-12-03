// The code lateral load windows' contents (Define > Load Patterns): a pattern's settings as the texts and choices
// of a window, and back. Kept apart from the windows so that every pattern of the reference probes can be read
// into a window and saved again (lateralForms.test.ts). Lengths are typed in display units; everything else as
// the model format has it (wind speed in mph for ASCE 7, V0 in m/s for KDS 41 12 00).

import type { Key } from "./messages";
import { inputNumber } from "../units/numbers";
import type { UnitFormat } from "../units/display";
import type { Asce716Seismic, Asce716Wind, AreaCp, EccOverride, SeismicDirection, SeismicSpectrum, WindWidth } from "./types";

/** The codes of a Seismic pattern's loads, and of a Wind pattern's. */
export type SeismicKind = "asce7-16" | "asce7-22" | "kds41-17-00";
export type WindKind = "asce7-16" | "asce7-22" | "kds41-12-00";

/** A pattern's settings or a message (an i18n key) saying what to change. */
export type FormResult<T> = { spec: T } | { error: Key };

const num = (v: number | undefined) => (v === undefined ? "" : inputNumber(v));

/** Reads the number texts of `keys`: blank ones are left out; null when one is not a number. */
function readNumbers<K extends string>(text: Record<K, string>, keys: readonly K[]): Partial<Record<K, number>> | null {
  const out: Partial<Record<K, number>> = {};
  for (const k of keys) {
    const s = text[k].trim();
    if (s === "") continue;
    const v = Number(s);
    if (!Number.isFinite(v)) return null;
    out[k] = v;
  }
  return out;
}

// ---- Seismic ----

export const SEISMIC_NUMS = ["ecc_ratio", "t", "ct", "x", "ss", "s1", "tl", "fa", "fv", "sds", "sd1", "s", "r", "omega", "cd", "ie"] as const;
export type SeismicNum = (typeof SEISMIC_NUMS)[number];

/** An eccentricity overwrite as typed (the distance in display units). */
export interface OverrideRow {
  story: string;
  diaphragm: string;
  distance: string;
}

/** A point of an ASCE 7-22 Method 1 spectrum as typed: T (s) and Sa (g). */
export interface PointRow {
  t: string;
  sa: string;
}

export interface SeismicState {
  dirs: SeismicDirection[];
  period: "approximate" | "program" | "user";
  num: Record<SeismicNum, string>;
  /** ASCE 7-16: A to E, or "" with Fa and Fv given; KDS: S1 to S5. */
  site: string;
  /** ASCE 7-22: Method 1 (a spectrum) or 2 (SDS and SD1). */
  method: 1 | 2;
  /** KDS: the design values from the zone and site class, or SDS and SD1 given. */
  kdsFrom: "zone" | "values";
  zone: "I" | "II" | "User";
  deep: boolean;
  points: PointRow[];
  top: string;
  bottom: string;
  overrides: OverrideRow[];
}

/** A new pattern's values (Ct and x: ASCE 7 for hn in feet, KDS in metres). */
const SEISMIC_DEFAULTS: Record<SeismicKind, Partial<Record<SeismicNum, number>>> = {
  "asce7-16": { ecc_ratio: 0.05, ct: 0.02, x: 0.75, ss: 1, s1: 0.4, tl: 8, r: 8, omega: 3, cd: 5.5, ie: 1 },
  "asce7-22": { ecc_ratio: 0.05, ct: 0.02, x: 0.75, sds: 1, sd1: 0.6, tl: 8, r: 8, omega: 3, cd: 5.5, ie: 1 },
  "kds41-17-00": { ecc_ratio: 0.05, ct: 0.0466, x: 0.9, tl: 5, r: 8, omega: 3, cd: 5.5, ie: 1 },
};

/** The numbers that keep their default in the window when a pattern's settings leave them out. */
const SEISMIC_FILLED: readonly SeismicNum[] = ["ecc_ratio", "ct", "x", "ss", "s1", "tl", "r", "omega", "cd"];

type AnySeismic = Partial<Omit<Asce716Seismic, "site">> & Partial<Omit<SeismicSpectrum, "site">> & { site?: string };

/** A window's contents from a pattern's settings of that code (none: a new pattern's). */
export function seismicState(kind: SeismicKind, spec: Asce716Seismic | SeismicSpectrum | undefined, u: UnitFormat): SeismicState {
  const s = (spec ?? {}) as AnySeismic;
  const d = SEISMIC_DEFAULTS[kind];
  const text = {} as Record<SeismicNum, string>;
  for (const k of SEISMIC_NUMS) {
    const v = s[k as keyof AnySeismic] as number | undefined;
    text[k] = num(v ?? (!spec || SEISMIC_FILLED.includes(k) ? d[k] : undefined));
  }
  const kds = kind === "kds41-17-00";
  const values = kds && s.sds !== undefined && s.sd1 !== undefined && s.zone === undefined;
  return {
    dirs: s.directions?.length ? structuredClone(s.directions) : [{ dir: s.dir ?? "X", ...(s.eccentricity ? { eccentricity: s.eccentricity } : {}) }],
    // Settings without a period have the user's (the model format's default); a new pattern starts approximate.
    period: s.period ?? (spec ? "user" : "approximate"),
    num: text,
    site: kind === "asce7-16" ? (s.site ?? (s.fa !== undefined ? "" : "D")) : kds ? (s.site ?? "S4") : "",
    method: s.method === 1 ? 1 : 2,
    kdsFrom: values ? "values" : "zone",
    zone: s.zone ?? "I",
    deep: !!s.deep_stiff_site,
    points: (s.spectrum ?? []).map(([t, sa]) => ({ t: num(t), sa: num(sa) })),
    top: s.top_story ?? "",
    bottom: s.bottom_story ?? "",
    overrides: (s.ecc_overrides ?? []).map((o) => ({ story: o.story, diaphragm: o.diaphragm, distance: u.show(o.distance, "distance") })),
  };
}

/** A pattern's settings from a window's contents; the values' ranges are checked when they are set (ops). */
export function seismicSpec(kind: SeismicKind, st: SeismicState, u: UnitFormat): FormResult<Asce716Seismic | SeismicSpectrum> {
  const v = readNumbers(st.num, SEISMIC_NUMS);
  if (!v) return { error: "al.numbers" };
  // A missing Ie gets the R message on purpose: its text asks for both R and Ie.
  if (v.ie === undefined) return { error: "err.seismicR" };
  const common: AnySeismic = {};
  if (st.dirs.length === 1) {
    common.dir = st.dirs[0].dir;
    if (st.dirs[0].eccentricity) common.eccentricity = st.dirs[0].eccentricity;
  } else common.directions = structuredClone(st.dirs);
  if (v.ecc_ratio !== undefined && v.ecc_ratio !== 0.05) common.ecc_ratio = v.ecc_ratio;
  if (st.overrides.length) {
    const rows: EccOverride[] = [];
    for (const r of st.overrides) {
      const distance = u.read(r.distance, "distance");
      if (distance === null) return { error: "al.numbers" };
      rows.push({ story: r.story, diaphragm: r.diaphragm, distance });
    }
    common.ecc_overrides = rows;
  }
  common.period = st.period;
  if (st.period === "user") common.t = v.t ?? NaN;
  // The period from the modes is at most Cu Ta: it needs Ct and x as the approximate one does.
  else Object.assign(common, { ct: v.ct ?? NaN, x: v.x ?? NaN });
  const tail: AnySeismic = { r: v.r ?? NaN, ie: v.ie };
  for (const k of ["omega", "cd"] as const) if (v[k] !== undefined) tail[k] = v[k];
  if (st.top) tail.top_story = st.top;
  if (st.bottom) tail.bottom_story = st.bottom;

  if (kind === "asce7-16") {
    const spec: AnySeismic = { ...common, ss: v.ss ?? NaN, s1: v.s1 ?? NaN, tl: v.tl ?? NaN };
    if (st.site) spec.site = st.site as Asce716Seismic["site"];
    else if (v.fa === undefined || v.fv === undefined) return { error: "al.faFv" };
    else Object.assign(spec, { fa: v.fa, fv: v.fv });
    return { spec: { ...spec, ...tail } as Asce716Seismic };
  }
  const spec: AnySeismic = { ...common };
  if (kind === "asce7-22") {
    if (st.method === 1) {
      spec.method = 1;
      spec.sds = v.sds ?? NaN;
      if (v.sd1 !== undefined) spec.sd1 = v.sd1;
      const pts: [number, number][] = [];
      for (const p of st.points) {
        const t = Number(p.t.trim() === "" ? NaN : p.t);
        const sa = Number(p.sa.trim() === "" ? NaN : p.sa);
        if (!Number.isFinite(t) || !Number.isFinite(sa)) return { error: "al.numbers" };
        pts.push([t, sa]);
      }
      spec.spectrum = pts;
    } else Object.assign(spec, { sds: v.sds ?? NaN, sd1: v.sd1 ?? NaN, tl: v.tl ?? NaN });
    if (v.s1) spec.s1 = v.s1;
  } else {
    if (st.kdsFrom === "values") Object.assign(spec, { sds: v.sds ?? NaN, sd1: v.sd1 ?? NaN });
    else {
      spec.zone = st.zone;
      if (st.zone === "User") spec.s = v.s ?? NaN;
      spec.site = st.site as SeismicSpectrum["site"];
      if (st.deep) spec.deep_stiff_site = true;
    }
    spec.tl = v.tl ?? NaN;
  }
  return { spec: { ...spec, ...tail } as SeismicSpectrum };
}

/**
 * ASCE 7-22's SDS of a spectrum (T in s, Sa in g; T increasing): 90 % of its largest Sa for periods from 0.2 to 5 s,
 * Sa linear between the points (0 when no point lies there; docs/SOURCES.md).
 */
export function sdsOfPoints(points: [number, number][]): number {
  const at = (t: number) => {
    const k = points.findIndex((p) => p[0] >= t);
    if (k < 0) return NaN;
    if (k === 0) return points[0][0] === t ? points[0][1] : NaN;
    const [a, b] = [points[k - 1], points[k]];
    return a[1] + ((b[1] - a[1]) * (t - a[0])) / (b[0] - a[0]);
  };
  const vals = [at(0.2), at(5), ...points.filter((p) => p[0] >= 0.2 && p[0] <= 5).map((p) => p[1])].filter(Number.isFinite);
  return vals.length ? 0.9 * Math.max(...vals) : 0;
}

// ---- Wind ----

export const WIND_NUMS = [
  "angle", "e1", "e2", "speed", "kzt", "ke", "gust", "kd", "importance", "damping", "damping_across", "damping_torsion",
  "damping_accel", "damping_accel_across", "damping_accel_torsion", "scale_along", "scale_across", "scale_torsion", "ce",
  "gd", "beta", "frequency_x", "frequency_y", "cp_windward", "cp_leeward", "cp_windward_second", "cp_leeward_second", "solidity",
] as const;
export type WindNum = (typeof WIND_NUMS)[number];
export const WIND_LENGTHS = ["parapet", "height", "width", "depth"] as const;
export type WindLength = (typeof WIND_LENGTHS)[number];

/** A wind width row as typed (lengths in display units). */
export interface WidthRow {
  story: string;
  diaphragm: string;
  width: string;
  depth: string;
  x: string;
  y: string;
}
export const WIDTH_KEYS = ["width", "depth", "x", "y"] as const;

/** An area's pressure coefficient as typed. */
export interface AreaCpRow {
  area: string;
  cp: string;
  face: "windward" | "leeward";
}

export type ExposureFrom = "diaphragms" | "areas" | "frames" | "areas-and-frames";

export interface WindState {
  num: Record<WindNum, string>;
  len: Record<WindLength, string>;
  all: boolean;
  caseNo: string;
  exposure: string;
  top: string;
  bottom: string;
  cpUser: boolean;
  /** ASCE 7-22: the second wind's pressure coefficients given. */
  cpSecond: boolean;
  exposureFrom: ExposureFrom;
  areaCp: AreaCpRow[];
  widths: WidthRow[];
  /** KDS 41 12 00. */
  simplified: boolean;
  flexible: boolean;
  highRise: boolean;
  across: boolean;
  torsion: boolean;
  response: boolean;
}

const ASCE_WIND: Partial<Record<WindNum, number>> = { angle: 0, e1: 0.15, e2: 0.15, speed: 115, kzt: 1, ke: 1, gust: 0.85, kd: 0.85, cp_windward: 0.8, cp_leeward: -0.5, cp_windward_second: 0.8, cp_leeward_second: -0.5 };
const KDS_WIND: Partial<Record<WindNum, number>> = {
  angle: 0, speed: 30, kzt: 1, kd: 1, importance: 1, damping: 0.01, damping_across: 0.01, damping_torsion: 0.01, damping_accel: 0.01,
  damping_accel_across: 0.01, damping_accel_torsion: 0.01, scale_along: 1, scale_across: 1, scale_torsion: 1, ce: 1,
};
/** Values left out of the settings when they are these (the model format's defaults). */
const WIND_OMIT: Partial<Record<WindNum, number>> = {
  e1: 0.15, e2: 0.15, kzt: 1, ke: 1, gust: 0.85, importance: 1, damping: 0.01, damping_across: 0.01, damping_torsion: 0.01,
  damping_accel: 0.01, damping_accel_across: 0.01, damping_accel_torsion: 0.01, scale_along: 1, scale_across: 1, scale_torsion: 1, ce: 1,
};

/** A window's contents from a pattern's wind settings of that code (none: a new pattern's). */
export function windState(kind: WindKind, spec: Asce716Wind | undefined, u: UnitFormat): WindState {
  const w = (spec ?? {}) as Partial<Asce716Wind>;
  const d = kind === "kds41-12-00" ? KDS_WIND : ASCE_WIND;
  const text = {} as Record<WindNum, string>;
  for (const k of WIND_NUMS) text[k] = num((w[k] as number | undefined) ?? d[k]);
  // The second pair starts as the first.
  if (w.cp_windward_second === undefined && w.cp_windward !== undefined) text.cp_windward_second = num(w.cp_windward);
  if (w.cp_leeward_second === undefined && w.cp_leeward !== undefined) text.cp_leeward_second = num(w.cp_leeward);
  const len = {} as Record<WindLength, string>;
  for (const k of WIND_LENGTHS) len[k] = w[k] ? u.show(w[k], "distance") : "";
  return {
    num: text,
    len,
    all: !!w.all_cases,
    caseNo: String(w.case ?? 1),
    exposure: w.exposure ?? (kind === "kds41-12-00" ? "B" : "C"),
    top: w.top_story ?? "",
    bottom: w.bottom_story ?? "",
    cpUser: w.cp_windward !== undefined,
    cpSecond: w.cp_windward_second !== undefined,
    exposureFrom: w.exposure_from ?? "diaphragms",
    areaCp: (w.area_cp ?? []).map((c) => ({ area: c.area, cp: num(c.cp), face: c.face ?? "windward" })),
    widths: (w.widths ?? []).map((r) => ({ story: r.story, diaphragm: r.diaphragm, width: u.show(r.width, "distance"), depth: u.show(r.depth, "distance"), x: u.show(r.x, "distance"), y: u.show(r.y, "distance") })),
    simplified: !!w.simplified,
    flexible: !!w.flexible,
    highRise: !!w.high_rise,
    across: !!w.across,
    torsion: !!w.torsion,
    response: !!w.response,
  };
}

/** What a window shows of a code's wind settings (the others are not used by its choices and are not saved). */
export function windShows(kind: WindKind, st: WindState) {
  const kds = kind === "kds41-12-00";
  const diaphragms = st.exposureFrom === "diaphragms";
  // The simplified procedure takes exposure from the diaphragms only.
  const general = !kds || !(diaphragms && st.simplified);
  return {
    kds,
    diaphragms,
    general,
    areas: st.exposureFrom === "areas" || st.exposureFrom === "areas-and-frames",
    frames: kds && (st.exposureFrom === "frames" || st.exposureFrom === "areas-and-frames"),
    /** ASCE 7 load cases, Ke, G and the user pressure coefficients. */
    cases: !kds && diaphragms,
    cpSecond: kind === "asce7-22" && diaphragms && st.cpUser,
    simplified: kds && !general,
    flexible: kds && general && st.flexible,
    highRise: kds && general && diaphragms && st.highRise,
    across: kds && general && diaphragms && st.across,
    torsion: kds && general && diaphragms && st.highRise && st.torsion,
    response: kds && general && diaphragms && st.response,
  };
}

/** A pattern's wind settings from a window's contents; the values' ranges are checked when they are set (ops). */
export function windSpec(kind: WindKind, st: WindState, u: UnitFormat): FormResult<Asce716Wind> {
  const v = readNumbers(st.num, WIND_NUMS);
  if (!v) return { error: "al.numbers" };
  const len: Partial<Record<WindLength, number>> = {};
  for (const k of WIND_LENGTHS) {
    if (!st.len[k].trim()) continue;
    const x = u.read(st.len[k], "distance");
    if (x === null) return { error: "al.numbers" };
    len[k] = x;
  }
  const sh = windShows(kind, st);
  const spec: Asce716Wind = { angle: v.angle ?? 0, speed: v.speed ?? NaN };
  const put = (k: WindNum) => {
    if (v[k] !== undefined && v[k] !== WIND_OMIT[k]) (spec as unknown as Record<string, number>)[k] = v[k]!;
  };
  if (sh.cases) {
    if (st.all) spec.all_cases = true;
    else if (st.caseNo !== "1") spec.case = Number(st.caseNo) as 2 | 3 | 4;
    put("e1");
    put("e2");
  }
  if (sh.kds) spec.exposure = st.exposure as Asce716Wind["exposure"];
  else if (st.exposure !== "C") spec.exposure = st.exposure as "B" | "D";
  put("kzt");
  if (sh.kds) {
    spec.kd = v.kd ?? NaN;
    put("importance");
  } else {
    put("ke");
    put("gust");
    if (v.kd !== undefined && v.kd !== 0.85) spec.kd = v.kd;
  }
  if (sh.simplified) {
    spec.simplified = true;
    put("ce");
  }
  if (sh.flexible) {
    spec.flexible = true;
    put("damping");
  }
  if (sh.highRise) {
    spec.high_rise = true;
    for (const k of ["scale_along", "scale_across", "scale_torsion"] as const) put(k);
  }
  if (sh.across) spec.across = true;
  if (sh.torsion) spec.torsion = true;
  // The across-wind and torsional damping ratios serve those loads and the wind response's displacements.
  if (sh.highRise && (sh.across || sh.response)) put("damping_across");
  if (sh.torsion || (sh.highRise && sh.response)) put("damping_torsion");
  if (sh.response) {
    spec.response = true;
    if (!sh.flexible) put("damping");
    for (const k of ["damping_accel", "damping_accel_across", "damping_accel_torsion"] as const) put(k);
  }
  if (sh.kds) {
    if (!sh.simplified) for (const k of ["gd", "beta", "frequency_x", "frequency_y"] as const) put(k);
    for (const k of ["height", "width", "depth"] as const) if (len[k] !== undefined) spec[k] = len[k];
  }
  if (st.top) spec.top_story = st.top;
  if (st.bottom) spec.bottom_story = st.bottom;
  if (sh.diaphragms) {
    if (len.parapet) spec.parapet = len.parapet;
    if (!sh.kds && st.cpUser) {
      Object.assign(spec, { cp_windward: v.cp_windward ?? NaN, cp_leeward: v.cp_leeward ?? NaN });
      if (sh.cpSecond && st.cpSecond) Object.assign(spec, { cp_windward_second: v.cp_windward_second ?? NaN, cp_leeward_second: v.cp_leeward_second ?? NaN });
    }
    if (st.widths.length) {
      const rows: WindWidth[] = [];
      for (const r of st.widths) {
        const vals = WIDTH_KEYS.map((k) => u.read(r[k], "distance"));
        if (vals.some((x) => x === null)) return { error: "al.numbers" };
        const [width, depth, x, y] = vals as number[];
        rows.push({ story: r.story, diaphragm: r.diaphragm, width, depth, x, y });
      }
      spec.widths = rows;
    }
  } else {
    spec.exposure_from = st.exposureFrom as Asce716Wind["exposure_from"];
    if (sh.areas) {
      const rows: AreaCp[] = [];
      for (const r of st.areaCp) {
        const cp = r.cp.trim() === "" ? NaN : Number(r.cp);
        if (!Number.isFinite(cp)) return { error: "al.numbers" };
        rows.push({ area: r.area, cp, ...(r.face === "leeward" ? { face: "leeward" as const } : {}) });
      }
      spec.area_cp = rows;
    }
    if (sh.frames) spec.solidity = v.solidity ?? NaN;
  }
  return { spec };
}
