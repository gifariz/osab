// Touch gestures on the model view: what two or three fingers do, worked out from their screen points.
// One finger acts as the left mouse button (tap selects or draws, drag draws a box); a long press opens the
// menu the right button opens. Two fingers turn the 3D view (they pan a plan or elevation view) and pinch
// zooms about their middle; three fingers pan.

/** A finger on the view, in CSS pixels from its top left corner. */
export interface ScreenPoint {
  x: number;
  y: number;
}

/** The fingers on the view as one gesture: their middle, their mean distance from it, how many. */
export interface Fingers {
  center: ScreenPoint;
  spread: number;
  count: number;
}

/** A held finger opens the menu after this long (ms), when it has not moved more than a click's slack. */
export const LONG_PRESS_MS = 550;

/** Below this spread (px) the fingers are too close together for their pinch to mean a zoom. */
const MIN_SPREAD = 8;

export function fingersOf(points: ScreenPoint[]): Fingers {
  const n = points.length;
  const center = { x: 0, y: 0 };
  for (const p of points) {
    center.x += p.x / n;
    center.y += p.y / n;
  }
  let spread = 0;
  for (const p of points) spread += Math.hypot(p.x - center.x, p.y - center.y) / n;
  return { center, spread, count: n };
}

/**
 * One step of a gesture from `prev` to `next` (the same fingers): how far their middle moved (px) and the
 * zoom factor of the pinch (above 1: the fingers spread, the model grows).
 */
export function gestureStep(prev: Fingers, next: Fingers): { dx: number; dy: number; scale: number } {
  const scale = prev.spread >= MIN_SPREAD && next.spread >= MIN_SPREAD ? next.spread / prev.spread : 1;
  return { dx: next.center.x - prev.center.x, dy: next.center.y - prev.center.y, scale };
}

/** What moving the fingers' middle does: two fingers turn the 3D view; otherwise (plan, elevation, three fingers) they pan. */
export const gestureMove = (view3d: boolean, count: number): "orbit" | "pan" => (view3d && count === 2 ? "orbit" : "pan");
