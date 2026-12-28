// Area contours on a swinging shape (a mode, a buckled shape, a deformed shape with Animate): the colour range of the
// whole swing, and how a colour follows it. At swing factor f a point's value is f times its value, so its place on
// the range moves with f; the view works that out per pixel from the corners' places at f = 1 (`swingRamp`, the same
// rule in the face shader), and nothing is built or recoloured per frame.

/** The displacement an area contour shows: its size, or one direction. */
export type ShapeContour = "U" | "UX" | "UY" | "UZ";

/**
 * The range a swinging shape's contour is coloured on: -m to m for a direction (m its largest size: the colours of
 * the two halves of the swing are each other's mirror), 0 to m for the size.
 */
export function swingRange(values: number[], c: ShapeContour): { min: number; max: number } {
  let m = 0;
  for (const v of values) m = Math.max(m, Math.abs(v));
  return c === "U" ? { min: 0, max: m } : { min: -m, max: m };
}

/** What the view needs to move the colours with the swing: whether it is the size, and the range's low end over its span. */
export function swingContour(range: { min: number; max: number }, c: ShapeContour): { size: boolean; low: number } {
  const span = range.max - range.min;
  return { size: c === "U", low: span > 0 ? range.min / span : 0 };
}

/**
 * The place on the range (0 at its low end, 1 at its high end) at swing factor `f` of a point at place `t` when
 * f = 1: (f v - min) / span for a direction, (|f| v - min) / span for the size.
 */
export function swingRamp(t: number, f: number, s: { size: boolean; low: number }): number {
  return s.size ? Math.abs(f) * (t + s.low) - s.low : f * t + (f - 1) * s.low;
}
