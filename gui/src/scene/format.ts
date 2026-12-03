import { fmt } from "../units/numbers";

export { fmt, inputNumber } from "../units/numbers";

/** "UX 30000, RY 25000": the non-zero spring stiffness values of a joint (ux … rz order); `num` formats a value (index 0-2 translations, 3-5 rotations). */
export function springText(k: number[], num: (v: number, i: number) => string = (v) => fmt(v)): string {
  const names = ["UX", "UY", "UZ", "RX", "RY", "RZ"];
  return names
    .map((d, i) => (k[i] ? `${d} ${num(k[i], i)}` : ""))
    .filter(Boolean)
    .join(", ");
}
