// Nonlinear material curve generators and validation helpers (W5 piece 2).
// Pure functions in base model units (kN, m -> stress in kN/m² = kPa; 1 MPa = 1000 kPa).

import type { Id, Material, Model } from "./types";

/** 1 psi in base stress units (kN/m² = kPa). */
const KPA_PER_PSI = 6.894_757_293_168;

/** Default steel elastic modulus in base units (200,000 MPa = 200e6 kN/m²). */
const DEFAULT_STEEL_E = 200e6;

/** First hardening knot strain of the rebar curve (0.01 + (0.09 - 0.01) / 9). */
const REBAR_HARDENING_STRAIN = 0.01 + (0.09 - 0.01) / 9;

/**
 * Unconfined concrete curve knots (strain, stress in kN/m²; compression negative),
 * following Mander's formula.
 */
export function manderPoints(
  fc: number,
  strainAtFc = 0.002,
  E = (2 * fc) / strainAtFc,
  strainAtUltimate = 0.006,
  finalSlope = -0.1,
): [number, number][] {
  const e0 = strainAtFc;
  const eu = strainAtUltimate;
  const sf = Math.abs(finalSlope) > 0 ? Math.abs(finalSlope) : 0.1;
  const eSec = fc / e0;
  if (!(E > eSec)) {
    throw new RangeError("For the Mander curve, E must be above f'c / strain at f'c.");
  }
  const r = E / (E - eSec);
  const fM = (eps: number) => {
    const x = eps / e0;
    return (fc * x * r) / (r - 1 + Math.pow(x, r));
  };

  // Compression knots K1..K7 (positive magnitudes, written as negative strain/stress).
  const e1 = (0.2 * fc) / E;
  const s1 = -0.2 * fc;
  const e2 = e1 + (e0 - e1) / 3;
  const s2 = -fM(e2);
  const e3 = e1 + (2 * (e0 - e1)) / 3;
  const s3 = -fM(e3);
  const s4 = -fc;
  const e5 = 0.5 * (e0 + eu);
  const s5 = -fM(e5);
  const s6 = -fM(eu);

  // Leave out K5 when it lies on chord K4–K6 (to 1e-9 relative).
  const s5Chord = 0.5 * (s4 + s6);
  const keepK5 = Math.abs(s5 - s5Chord) > 1e-9 * Math.max(Math.abs(s4), Math.abs(s6));

  // Leave out K7 when the chord ending at K6 already falls at -sf * E (to 1e-9 relative).
  const prevE = keepK5 ? e5 : e0;
  const prevS = keepK5 ? s5 : s4;
  const segSlope = (s6 - prevS) / (-eu - -prevE);
  const floorS = -0.001 * fc;
  const e7 = eu + (-s6 - 0.001 * fc) / (sf * E);
  const keepK7 = e7 > eu && Math.abs(segSlope - -sf * E) > 1e-9 * (sf * E);

  // Tension knots T1, T2: tension falling slope is always -0.1 * E regardless of finalSlope.
  const ft = 7.5 * Math.sqrt(fc * KPA_PER_PSI);
  const et1 = ft / E;
  const et2 = 11 * et1;

  const pts: [number, number][] = [];
  if (keepK7) pts.push([-e7, floorS]);
  pts.push([-eu, s6]);
  if (keepK5) pts.push([-e5, s5]);
  pts.push([-e0, s4], [-e3, s3], [-e2, s2], [-e1, s1], [0, 0], [et1, ft], [et2, 0]);
  return pts;
}

/**
 * Bilinear steel curve knots (strain, stress in kN/m²), the same way in tension
 * and compression.
 */
export function bilinearPoints(fy: number, fu: number, E = DEFAULT_STEEL_E): [number, number][] {
  const ey = fy / E;
  const e1 = ey < REBAR_HARDENING_STRAIN ? REBAR_HARDENING_STRAIN : ey * 10;
  const f1 = fy + (fu - fy) / 3;
  return [
    [-e1, -f1],
    [-ey, -fy],
    [0, 0],
    [ey, fy],
    [e1, f1],
  ];
}

/**
 * Validates nonlinear stress-strain points: finite numbers, strictly increasing strains,
 * (0, 0) present, at least one point on each side, and each stress matching its strain's sign or 0.
 */
export function validateNonlinearPoints(points: [number, number][]): boolean {
  if (points.length < 3) return false;
  let hasZero = false;
  let hasNeg = false;
  let hasPos = false;
  for (let i = 0; i < points.length; i++) {
    const [e, s] = points[i];
    if (!Number.isFinite(e) || !Number.isFinite(s)) return false;
    if (i > 0 && !(e > points[i - 1][0])) return false;
    if (e === 0) {
      if (s !== 0) return false;
      hasZero = true;
    } else if (e < 0) {
      if (s > 0) return false;
      hasNeg = true;
    } else {
      if (s < 0) return false;
      hasPos = true;
    }
  }
  return hasZero && hasNeg && hasPos;
}

/** Area sections (and any areas with overrides) whose wall_reinforcement uses material `id`. */
export function wallSectionsUsingMaterial(model: Model, id: Id): string[] {
  const out: string[] = [];
  for (const s of model.area_sections) {
    if (s.wall_reinforcement && (s.wall_reinforcement.concrete === id || s.wall_reinforcement.steel === id)) {
      out.push(s.id);
    }
  }
  for (const a of model.areas) {
    if (a.wall_reinforcement && (a.wall_reinforcement.concrete === id || a.wall_reinforcement.steel === id)) {
      if (!out.includes(a.id)) out.push(a.id);
    }
  }
  return out;
}

export function isConcreteNonlinear(m: Material): boolean {
  return m.nonlinear?.hysteresis === "concrete";
}

export function isSteelNonlinear(m: Material): boolean {
  return !!m.nonlinear && m.nonlinear.hysteresis !== "concrete";
}

/** Solver range check (solver/src/model/fibers.rs): positive whole numbers, max >= 2. */
export function validateFiberCounts(concrete: number, steel: number): boolean {
  return Number.isInteger(concrete) && Number.isInteger(steel) && concrete >= 1 && steel >= 1 && Math.max(concrete, steel) >= 2;
}
