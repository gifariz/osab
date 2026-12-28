import { describe, expect, it } from "vitest";

import { fingersOf, gestureMove, gestureStep } from "./touch";
import { isCrossingBox } from "./Viewport";

describe("touch gestures on the model view", () => {
  it("takes the fingers' middle and their mean distance from it", () => {
    expect(fingersOf([{ x: 0, y: 0 }, { x: 100, y: 0 }])).toEqual({ center: { x: 50, y: 0 }, spread: 50, count: 2 });
    const three = fingersOf([{ x: 0, y: 0 }, { x: 60, y: 0 }, { x: 30, y: 90 }]);
    expect(three.center).toEqual({ x: 30, y: 30 });
    expect(three.count).toBe(3);
  });

  it("moves with the middle and zooms with the pinch", () => {
    const a = fingersOf([{ x: 0, y: 0 }, { x: 100, y: 0 }]);
    // Both fingers 20 px right and 10 px down: a move, no zoom.
    expect(gestureStep(a, fingersOf([{ x: 20, y: 10 }, { x: 120, y: 10 }]))).toEqual({ dx: 20, dy: 10, scale: 1 });
    // Spread from 100 to 200 px apart about the same middle: twice as close.
    expect(gestureStep(a, fingersOf([{ x: -50, y: 0 }, { x: 150, y: 0 }]))).toEqual({ dx: 0, dy: 0, scale: 2 });
    // Fingers nearly on one spot: no zoom from their jitter.
    const close = fingersOf([{ x: 0, y: 0 }, { x: 4, y: 0 }]);
    expect(gestureStep(close, fingersOf([{ x: 0, y: 0 }, { x: 8, y: 0 }])).scale).toBe(1);
  });

  it("turns the 3D view with two fingers and pans otherwise", () => {
    expect(gestureMove(true, 2)).toBe("orbit");
    expect(gestureMove(true, 3)).toBe("pan");
    expect(gestureMove(false, 2)).toBe("pan");
    expect(gestureMove(false, 3)).toBe("pan");
  });
});

describe("box selection", () => {
  it("is a crossing box (what it touches) only when dragged right to left", () => {
    expect(isCrossingBox(100, 40)).toBe(true);
    expect(isCrossingBox(40, 100)).toBe(false);
  });
});
