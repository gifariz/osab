// The viewport contract. It draws plain scene data and reports clicks in terms of ids and points.
// It knows nothing about the model, so a different renderer (e.g. native wgpu) can replace
// ThreeViewport by implementing this interface.

import type { Vec3 } from "../model/types";
import type { Bounds, PickRef, PickStyle, SceneData } from "../scene/types";
import type { ViewSpec } from "../state/store";

export interface ClickEvent {
  /** Object under the mouse (joints win over members, members over areas). */
  pick: PickRef | null;
  /** Snap point under the mouse (grid intersection or joint), when snapping is on. */
  snap: Vec3 | null;
  /** Where a new point goes: the snap point, else the point on the plan/elevation plane rounded to
   * the snap step (null in the 3D view or when snapping is off). */
  point: Vec3 | null;
  /** The point on the plan/elevation plane under the mouse, not rounded (null in the 3D view). */
  planePoint: Vec3 | null;
  shift: boolean;
  ctrl: boolean;
}

/**
 * A selection box dragged right to left takes what it touches (a crossing box, drawn dashed); dragged left to
 * right, what lies wholly inside it. Shift makes either take objects off the selection instead of adding them.
 */
export const isCrossingBox = (fromX: number, toX: number) => toX < fromX;

export interface BoxEvent {
  picks: PickRef[];
  /** Dragged right-to-left: everything the box touches (crossing selection). */
  crossing: boolean;
  shift: boolean;
  ctrl: boolean;
}

export interface ViewportEvents {
  hover: (pick: PickRef | null) => void;
  click: (e: ClickEvent) => void;
  box: (e: BoxEvent) => void;
  /** Point under the mouse: the snap point, or the point on the view plane (plan/elevation). */
  cursor: (p: Vec3 | null, snapped: boolean) => void;
  /** Right click without dragging: the object under the mouse and the page position, for a right-click menu. */
  context: (e: ContextEvent) => void;
}

export interface ContextEvent {
  /** Object under the mouse (as for a click). */
  pick: PickRef | null;
  /** Page position of the mouse (CSS pixels from the window's top left). */
  clientX: number;
  clientY: number;
}

export interface Interaction {
  /** What hovering and clicking can pick. */
  pick: "all" | "nodes" | "none";
  snap: boolean;
  /** Free points on the plan/elevation plane are rounded to this step (model length units). */
  step: number;
  /** Left-drag draws a selection box. */
  box: boolean;
  /** Points clicked so far while drawing (a member's start, an area's corners): a rubber band runs
   * through them to the mouse. */
  rubber: Vec3[];
  /** Close the rubber band back to its first point (drawing an area). */
  rubberClosed: boolean;
  /** Mark only snap points (no free points on the view plane), e.g. joints of the deformed shape. */
  snapOnly?: boolean;
}

/**
 * Sizes on screen, CSS pixels (Preferences): texts at their smallest at the zoom to fit, growing with the zoom up
 * to their largest; a joint dot; the line of a member; symbols (supports, springs, links). Other lines and dots
 * keep their proportions to these.
 */
export interface DrawSizes {
  text: [number, number];
  joint: number;
  line: number;
  symbol: number;
}

/**
 * Where a view looks from, whatever the view's size on screen: the point it turns about (`target`), the direction it
 * looks (`forward`, towards the scene) and its up, and `half` the height it shows at the target (model units).
 */
export interface ViewCamera {
  target: Vec3;
  forward: Vec3;
  up: Vec3;
  half: number;
}

export const DEFAULT_DRAW_SIZES: DrawSizes ={ text: [8, 12], joint: 3, line: 1, symbol: 10 };
/** The width the drawing data gives a member's line, and the size of a joint dot (the sizes above scale them). */
export const FRAME_LINE_PX = 3;
export const JOINT_DOT_PX = 6;

export interface Viewport {
  /**
   * The model (`base`) and the results drawn over it. `overlay` gives the results' items; it is called only
   * when it is not the one drawn already (the same function keeps the results layer as it is), so nothing has
   * to keep the items once they are drawn. A new `base` with the same `overlay` builds only the model's layer.
   */
  setScene(base: SceneData, overlay: (() => SceneData) | null): void;
  /** Selected and highlighted objects of the model drawn in these styles (by `pickKey`); the rest as built. */
  setStyles(styles: Map<string, PickStyle>): void;
  /** Mode animation: the results' displacements drawn at this fraction (-1..1) of their full size. */
  setSwing(swing: number): void;
  /**
   * How the results' contour colours follow the swing (a swinging shape's: `ResultsScene.contourSwing`); null: they
   * stay as built.
   */
  setContourSwing(s: { size: boolean; low: number } | null): void;
  /** The results' items (a `live` scene) have new `motion`: draw it (nothing else is built again). */
  refreshMotion(): void;
  /** The view's size in device pixels. */
  viewSize(): { width: number; height: number };
  /**
   * The view drawn now into a picture of `width` x `height` pixels (an animation's frame): the same camera with the
   * view fitted (what it shows stays in, a different shape shows more), lines, dots and texts grown in step with
   * it, on `background`, the shape at `swing` when given. The view on screen is left as it was.
   */
  captureFrame(o: { width: number; height: number; background: string; swing?: number }): HTMLCanvasElement;
  /** Background colour and the colour of hover highlights, snap marker and rubber band. */
  setColors(background: string, hover: string): void;
  /** Sizes of texts, joint dots, lines and symbols. */
  setSizes(sizes: DrawSizes): void;
  /** The 3D view in parallel projection (no perspective) or not; plan and elevation views always are. */
  setParallel(on: boolean): void;
  setView(view: ViewSpec, bounds: Bounds, fit: boolean): void;
  setSnapPoints(points: Vec3[]): void;
  setInteraction(i: Interaction): void;
  zoomToFit(): void;
  /** Shows the view `factor` times larger (below 1: smaller) about its middle. */
  zoomBy(factor: number): void;
  /** Where the view looks from now. */
  getCamera(): ViewCamera;
  /**
   * Looks from `camera` (a camera got before, kept in the model file). A plan or elevation view takes only its target,
   * on its own plane, and the height it shows; it keeps its own direction.
   */
  setCamera(camera: ViewCamera): void;
  /** The object at a screen point (CSS pixels, relative to the viewport), as a click would pick it. */
  objectAt(x: number, y: number): PickRef | null;
  /** Screen position (CSS pixels, relative to the viewport) of a world point, or null if hidden. */
  project(p: Vec3): { x: number; y: number } | null;
  on<K extends keyof ViewportEvents>(event: K, handler: ViewportEvents[K]): () => void;
  dispose(): void;
}
