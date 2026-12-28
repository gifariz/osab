// CEB-FIP 90 and CEB-FIP 2010 concrete time-dependent laws (mirrors solver/src/time/laws.rs).
// Age t, t0 in days; notional size hMm in mm; mean compressive strength fcmMpa in MPa.

import type { MaterialTime } from "./types";

/** Modulus of the bars for creep when none is entered (29,000 ksi in kN/m²). */
export const DEFAULT_BAR_E = 199947978.79595762;

export interface CreepLawInput {
  time: MaterialTime;
  /** Notional size h_0 in mm (2 A_c / u). */
  hMm: number;
  /** Mean compressive strength f_cm in MPa (= f'_c + 8 MPa). */
  fcmMpa: number;
}

/** Mean compressive strength f_cm (MPa) from characteristic f'_c in kN/m² (kPa). */
export function fcmMpaFromFc(fcKnM2: number): number {
  return fcKnM2 / 1000 + 8;
}

/** Ratio E(t) / E(28) at concrete age t (days). Returns 1 when strength gain (aging) is off. */
export function modulusFactor(time: MaterialTime, t: number): number {
  if (time.aging !== true) return 1;
  const s = time.cement_s ?? 0.25;
  return Math.exp(0.5 * s * (1 - Math.sqrt(28 / t)));
}

/** Elastic modulus E(t) at concrete age t (days), in the same units as E28. */
export function modulusAtAge(E28: number, time: MaterialTime, t: number): number {
  return E28 * modulusFactor(time, t);
}

/** Creep coefficient phi(t, t0) for loading at age t0 (days) and observation at age t (days). */
export function creepPhi(input: CreepLawInput, t: number, t0: number): number {
  const { time, hMm: h, fcmMpa: f } = input;
  const dt = t - t0;
  if (dt <= 0 || time.creep !== true) return 0;
  const r = time.humidity ?? 0.5;
  const age = 0.1 + Math.pow(t0, 0.2);
  if (time.code === "ceb-fip-2010") {
    const a = Math.sqrt(35 / f);
    const bh = Math.min(1.5 * h + 250 * a, 1500 * a);
    const basic = (1.8 / Math.pow(f, 0.7)) * Math.log1p(Math.pow(30 / t0 + 0.035, 2) * dt);
    return (
      basic +
      ((412 / Math.pow(f, 1.4)) * (1 - r)) /
        Math.cbrt(0.001 * h) /
        age *
        Math.pow(dt / (bh + dt), 1 / (2.3 + 3.5 / Math.sqrt(t0)))
    );
  }
  const bh = Math.min(250 + 1.5 * h * (1 + Math.pow(1.2 * r, 18)), 1500);
  return (
    (((1 + (1 - r) / (0.46 * Math.cbrt(h / 100))) * 5.3) / Math.sqrt(f / 10) / age) *
    Math.pow(dt / (bh + dt), 0.3)
  );
}

/** Total shrinkage strain eps_sh(t) at concrete age t (days). Negative = shortening. */
export function shrinkageStrain(input: CreepLawInput, t: number): number {
  const { time, hMm: h, fcmMpa: f } = input;
  if (time.shrinkage !== true) return 0;
  const r = time.humidity ?? 0.5;
  const dt = Math.max(t - (time.shrinkage_start ?? 0), 0);
  const drying = Math.sqrt(dt / (0.035 * h * h + dt));
  const g = (limit: number) => (r >= limit ? 0.25 : -1.55 * (1 - Math.pow(r, 3)));
  if (time.code === "ceb-fip-2010") {
    return (
      -700e-6 * Math.pow(f / (60 + f), 2.5) * (1 - Math.exp(-0.2 * Math.sqrt(t))) +
      660e-6 * Math.exp(-0.012 * f) * g(0.99 * Math.min(Math.pow(35 / f, 0.1), 1)) * drying
    );
  }
  return (160 + 10 * (time.shrinkage_coefficient ?? 5) * (9 - f / 10)) * 1e-6 * g(0.99) * drying;
}

/** Whether a solver run note is one of the two time-effects warnings (young age 0, or large force shift per time step). */
export function isTimeEffectsWarning(note: string): boolean {
  return (
    (note.startsWith("Warning: staged case ") && note.includes("at an age of 0 days")) ||
    note.includes("moved by more than a fifth")
  );
}
