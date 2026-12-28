// What a window did not change stays as the model has it: a number shown in the
// display units and read back, and a field missing in the model that the window gives its default.

type Plain = Record<string, unknown>;

const isObject = (v: unknown): v is Plain => typeof v === "object" && v !== null;

/** A window shows a number with 12 digits in the display units: what it reads back differs by no more than this part. */
const READ_BACK = 1e-11;

/** Whether `b` is `a` but for numbers read back. */
export function onlyReadBack(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a === "number" && typeof b === "number") return Math.abs(a - b) <= READ_BACK * Math.abs(a);
  if (!isObject(a) || !isObject(b) || Array.isArray(a) !== Array.isArray(b)) return false;
  for (const k in b) if (!(k in a) || !onlyReadBack(a[k], b[k])) return false;
  for (const k in a) if (!(k in b)) return false;
  return true;
}

/** `b` with the parts of `a` at the same places that differ from it by numbers read back only. */
export function readBack(a: unknown, b: unknown): unknown {
  if (onlyReadBack(a, b)) return a;
  if (!isObject(a) || !isObject(b) || Array.isArray(a) !== Array.isArray(b)) return b;
  const out = (Array.isArray(b) ? [...b] : { ...b }) as Plain;
  for (const k in b) out[k] = readBack(a[k], b[k]);
  return out;
}

/**
 * `next`, written over `was`, with the fields of `defaults` as `was` has them where both say the same: one missing in
 * `was` stays missing when `next` gives its default, and one `was` gives with its default stays when `next` lacks it.
 * Numbers only read back stay those of `was`.
 */
export function asWritten<T extends object>(was: T | undefined, next: T, defaults: Partial<Record<keyof T, unknown>>): T {
  if (!was) return next;
  const [had, out] = [was as Plain, { ...next } as Plain];
  // An object may give only some of the default's fields.
  const isUsual = (usual: unknown, v: unknown) => v !== undefined && onlyReadBack(usual, isObject(usual) && isObject(v) ? { ...usual, ...v } : v);
  for (const [k, usual] of Object.entries(defaults)) {
    if (had[k] === undefined && isUsual(usual, out[k])) delete out[k];
    else if (out[k] === undefined && isUsual(usual, had[k])) out[k] = had[k];
  }
  return readBack(was, out) as T;
}

/** The same for each entry of a list that has as many entries as before. */
export const listAsWritten = <T extends object>(was: readonly T[] | undefined, next: T[], defaults: Partial<Record<keyof T, unknown>>): T[] =>
  was?.length === next.length ? next.map((x, i) => asWritten(was[i], x, defaults)) : next;
