import { describe, expect, it } from "vitest";

import { toKnM } from "../model/fileUnits";
import { addFrame, addNode, newModel } from "../model/ops";
import type { Model, Vec3 } from "../model/types";
import { savedFile } from "../model/test/savedFile";
import type { ViewCamera } from "../viewport/Viewport";
import { defaultDisplay } from "./slices/display";
import { emptySelection } from "./slices/selection";
import type { ViewSpec } from "./slices/views";
import { cameraOf, forgetLiveCamera, liveCamera, readViewState, savedMode, viewStateOf, withViewState } from "./viewState";

/** Two columns and a beam: joints 1 to 4, members M1 to M3. */
function portal(): Model {
  let m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
  for (const p of [
    [0, 0, 0],
    [0, 0, 4],
    [6, 0, 4],
    [6, 0, 0],
  ] as Vec3[])
    m = addNode(m, p).model;
  const props = { type: "frame" as const, material: "Steel", section: "FSEC1" };
  m = addFrame(m, "1", "2", props).model;
  m = addFrame(m, "2", "3", props).model;
  return addFrame(m, "4", "3", props).model;
}

const cam = (half: number): ViewCamera => ({ target: [3, 0, 2], forward: [0.6, 0.8, 0], up: [0, 0, 1], half });

function state(views: ViewSpec[], extra: Partial<Parameters<typeof viewStateOf>[0]> = {}): Parameters<typeof viewStateOf>[0] {
  return { views, activeView: 0, viewLayout: "side", hidden: emptySelection, selection: emptySelection, display: defaultDisplay(), ...extra };
}

describe("view state in the model file", () => {
  it("keeps only what differs from today's behaviour: no hidden, selected or display entries by default", () => {
    const v: ViewSpec = { kind: "3d", at: 0 };
    const out = viewStateOf(state([v]));
    expect(out.views).toEqual([{ kind: "3d", at: 0 }]);
    expect([out.activeView, out.viewLayout]).toEqual([0, "side"]);
    expect(out.hidden).toBeUndefined();
    expect(out.selection).toBeUndefined();
    expect(out.display).toBeUndefined();
    // A file without view state opens as before.
    expect(readViewState(portal())).toEqual({});
  });

  it("writes and reads back the views, their cameras, the hidden and selected objects and the display", () => {
    const m = portal();
    const a: ViewSpec = { kind: "3d", at: 0 };
    const b: ViewSpec = { kind: "plan", at: 4 };
    // View a is on screen; b was shown before (its camera kept when it left the screen).
    const getA = () => cam(5);
    const getB = () => cam(2);
    liveCamera(a, getA);
    liveCamera(b, getB);
    forgetLiveCamera(b, getB);
    const display = { ...defaultDisplay(), mode: "forces" as const, caseId: "DEAD", component: "V2" as const, scale: 2, showValues: true, contourRange: { min: -1, max: 1 } };
    const s = state([a, b], { activeView: 1, viewLayout: "tabs", hidden: { ...emptySelection, frames: ["M2"] }, selection: { ...emptySelection, nodes: ["1", "2"] }, display });
    const file = savedFile(withViewState(m, s));
    forgetLiveCamera(a, getA);

    expect(file.gui?.views).toEqual([{ kind: "3d", at: 0, camera: cam(5) }, { kind: "plan", at: 4, camera: cam(2) }]);
    expect([file.gui?.activeView, file.gui?.viewLayout]).toEqual([1, "tabs"]);
    expect(file.gui?.display).toEqual({ mode: "forces", caseId: "DEAD", component: "V2", scale: 2, showValues: true, contourRange: { min: -1, max: 1 } });
    expect(savedMode(file)).toBe("forces");

    const back = readViewState(file);
    expect(back.views).toEqual([a, b]);
    expect(back.activeView).toBe(1);
    expect(back.view).toBe(back.views![1]);
    expect(back.viewLayout).toBe("tabs");
    // The cameras come back with the views, for when they show.
    expect(cameraOf(back.views![0])).toEqual(cam(5));
    expect(cameraOf(back.views![1])).toEqual(cam(2));
    expect(back.hidden).toEqual({ ...emptySelection, frames: ["M2"] });
    expect(back.selection).toEqual({ ...emptySelection, nodes: ["1", "2"] });
    // The results view itself shows once the results are in (`savedMode`).
    expect(back.display).toEqual({ caseId: "DEAD", component: "V2", scale: 2, showValues: true, contourRange: { min: -1, max: 1 } });
    // Saved again unchanged, nothing differs.
    expect(withViewState(file, s).gui).toEqual(file.gui);
  });

  it("leaves out what the model lacks and entries it cannot use", () => {
    const m = portal();
    m.gui = {
      ...m.gui,
      views: [{ kind: "side", at: 0 }, { kind: "plan", at: "4" }, { kind: "elev-xz", at: 0, camera: { target: [0, 0], forward: [0, 1, 0], up: [0, 0, 1], half: 3 } }],
      activeView: 7,
      viewLayout: "grid",
      hidden: { frames: ["M9", "M1"], nodes: "1" },
      selection: { frames: ["M1", "M2", "M2"] },
      display: { mode: "rainbow", scale: "big", decimals: 3, loadsPattern: "NONE", reactionComponents: ["FX", 1], tensionSide: false },
    };
    const back = readViewState(m);
    expect(back.views).toEqual([{ kind: "elev-xz", at: 0 }]);
    expect(cameraOf(back.views![0])).toBeNull();
    expect(back.activeView).toBe(0);
    expect(back.viewLayout).toBe("side");
    expect(back.hidden).toEqual({ ...emptySelection, frames: ["M1"] });
    // A hidden object is not selected.
    expect(back.selection).toEqual({ ...emptySelection, frames: ["M2"] });
    expect(back.display).toEqual({ decimals: 3, tensionSide: false });
    expect(savedMode(m)).toBeNull();
    // No usable view: the views stay as `load` makes them.
    expect(readViewState({ ...m, gui: { views: [] } })).toEqual({});
  });

  it("a file in other units has its views' places and cameras in metres", () => {
    const raw = {
      ...JSON.parse(JSON.stringify(portal())),
      units: { force: "kN", length: "mm" },
      gui: { views: [{ kind: "plan", at: 4000, camera: { target: [3000, 0, 4000], forward: [0, 0, -1], up: [0, 1, 0], half: 5000 } }], activeView: 0, viewLayout: "side", display: { scale: 2 } },
    };
    const gui = (toKnM(raw).model as Model).gui as { views: { at: number; camera: ViewCamera }[]; display: unknown };
    expect(gui.views[0].at).toBeCloseTo(4);
    expect(gui.views[0].camera.target).toEqual([3, 0, 4]);
    expect(gui.views[0].camera.half).toBeCloseTo(5);
    expect(gui.views[0].camera.forward).toEqual([0, 0, -1]);
    expect(gui.display).toEqual({ scale: 2 });
  });
});
