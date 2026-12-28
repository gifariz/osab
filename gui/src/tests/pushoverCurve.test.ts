// @vitest-environment happy-dom
// The pushover curve: the monitors drawn by default (the case's control, the base
// reaction along it), a monitor's units, y turned so the curve rises; and the window drawn from the histories the
// backend gives: one curve per chosen case in display units, the cursor tied to the step the views show.

import { createElement } from "react";
import { flushSync } from "react-dom";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Which saved rows keep their values (bit 0 of the flags): all, unless a test says otherwise.
const kept = vi.hoisted(() => ({ flags: [1, 1, 1] }));

vi.mock("../ipc/backend", () => ({
  backend: {
    stepTable: vi.fn(async () => ({ coordinate: "level", rows: [0, 1, 2].map((n) => ({ number: n, flags: kept.flags[n], level: 0.5 * n, time: 0.1 * n, stage: 0, substep: 0 })) })),
    histories: vi.fn(async (index: number, monitors: string[]) => {
      // Case PUSH (results 1..5): the tip moves 0, 10, 20 mm, the base shear -0, -40, -50 kN; NEG pushes the other way.
      const tip = index >= 6 ? [0, -0.01, -0.02] : [0, 0.01, 0.02];
      const base = index >= 6 ? [0, 30, 45] : [0, -40, -50];
      const col = (m: string) => (m === "tip" ? tip : base);
      return { columns: monitors.map((m) => ({ monitor: m })), rows: [0, 1, 2].map((k) => monitors.map((m) => col(m)[k])) };
    }),
  },
}));

import { casesWithSteps, curveOf, defaultAxes, monitorQuantity } from "../model/pushoverCurve";
import { normalizeModel } from "../model/ops";
import type { CaseResult, Results } from "../model/types";
import { useStore } from "../state/store";
import { PushoverCurveDialog } from "../ui/dialogs/PushoverCurveDialog";

const model = () =>
  normalizeModel({
    nodes: [{ id: "A" }, { id: "B", x: 1 }],
    monitors: [
      { id: "tip", joint: "B", dof: "UX" },
      { id: "shearY", base: "FY" },
      { id: "shear", base: "FX" },
      { id: "rot", joint: "B", dof: "RZ" },
    ],
    load_patterns: [{ id: "P" }],
    load_cases: [
      { id: "DEAD", loads: [{ pattern: "P", scale: 1 }] },
      { id: "PUSH", loads: [{ pattern: "P", scale: 1 }], nonlinear: { control: { type: "displacement", joint: "B", dof: "UX", target: 0.02 } } },
      { id: "NEG", loads: [{ pattern: "P", scale: -1 }], nonlinear: { control: { type: "displacement", monitor: "tip", target: -0.02 } } },
    ],
  });

const r = (id: string, extra: Partial<CaseResult>) => ({ id, displacements: [], reactions: [], frames: [], links: [], pending: true, ...extra }) as CaseResult;
const steps = { count: 3, coordinate: "level" as const };
const results = (): Results => ({
  title: "",
  units: { force: "kN", length: "m" },
  notes: [],
  cases: [
    r("DEAD", {}),
    ...["PUSH", "NEG"].flatMap((id) => [
      ...[0, 1, 2].map((n) => r(id, { step: n, saved: { step: { snapshot: true } }, steps })),
      r(id, { step: "max", saved: { bounds: { count: 3 } }, steps }),
      r(id, { step: "min", saved: { bounds: { count: 3 } }, steps }),
    ]),
  ],
});

describe("the curve's rules", () => {
  it("lists the cases with steps and draws the control's monitor against the base reaction along it", () => {
    const m = model();
    expect(casesWithSteps(results())).toEqual(["PUSH", "NEG"]);
    expect(defaultAxes(m, ["PUSH"])).toEqual({ x: "tip", y: "shear" });
    expect(defaultAxes(m, ["NEG"])).toEqual({ x: "tip", y: "shear" });
    expect(defaultAxes({ ...m, monitors: [] }, ["PUSH"])).toEqual({ x: null, y: null });
    // No control (a case saving steps under load control): the first joint displacement monitor.
    expect(defaultAxes(m, ["DEAD"]).x).toBe("tip");
  });

  it("gives each monitor its units", () => {
    const q = (mon: object) => monitorQuantity({ id: "m", ...mon });
    expect([q({ joint: "B", dof: "UX" }), q({ joint: "B", dof: "RZ" }), q({ base: "FX" }), q({ base: "MZ" })]).toEqual(["displacement", "rotation", "force", "moment"]);
    expect([q({ joint: "B", dof: "UX", measure: "velocity" }), q({ joint: "B", dof: "RZ", measure: "velocity" }), q({ joint: "B", dof: "UX", measure: "acceleration" }), q({ joint: "B", dof: "RZ", measure: "acceleration" })]).toEqual(["velocity", "angularVelocity", "acceleration", "angularAcceleration"]);
    expect([q({ link: "L", measure: "deformation.U1" }), q({ link: "L", measure: "plastic.R3" }), q({ link: "L", measure: "force.M3" }), q({ story_drift: { story: "S", direction: "X" } }), q({ strain: { joints: ["A", "B"] } })]).toEqual(["displacement", "rotation", "moment", null, null]);
    expect([q({ wall: "W1", measure: "fiber.concrete_compression" }), q({ frame: "C1", hinge: 0, measure: "plastic.R3" }), q({ frame: "C1", hinge: 0, measure: "force.M3" })]).toEqual(["strain", "rotation", "moment"]);
  });

  it("turns y so the curve rises where x grows, only when asked", () => {
    const h = { columns: [], rows: [[0, 0], [0.01, -40], [0.02, -50]] };
    expect(curveOf(h, true)).toEqual({ points: [[0, -0], [0.01, 40], [0.02, 50]], turned: true });
    expect(curveOf(h, false).turned).toBe(false);
    expect(curveOf({ columns: [], rows: [[0, 0], [-0.01, 30]] }, true).turned).toBe(true);
    expect(curveOf({ columns: [], rows: [[0, 0], [0.01, 30]] }, true).turned).toBe(false);
  });
});

describe("the pushover curve window", () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    useStore.getState().load(model(), "push.osab", null);
    useStore.getState().setResults(results());
    useStore.getState().setDisplay({ caseId: "PUSH|1" });
    host = document.createElement("div");
    document.body.appendChild(host);
    root = createRoot(host);
  });
  afterEach(() => {
    root.unmount();
    host.remove();
  });
  const settle = async () => {
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
    flushSync(() => undefined);
  };

  it("draws the shown case in display units, the cursor at the shown step, and a click shows another step", async () => {
    flushSync(() => root.render(createElement(PushoverCurveDialog)));
    await settle();
    const plot = host.querySelector("svg[aria-label='Pushover curve']")!;
    expect(plot).not.toBeNull();
    expect(host.textContent).toContain("tip: B UX (mm)");
    expect(host.textContent).toContain("−shear: base FX (kN)");
    expect(plot.querySelectorAll("path.curve")).toHaveLength(1);
    // The cursor is step 1 of PUSH: 10 mm, 40 kN.
    expect(host.querySelector(".plot-readout")!.textContent).toBe("10, 40");
    flushSync(() => plot.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    expect(useStore.getState().display.caseId).toBe("PUSH|2");
  });

  it("moves the cursor over every row; the views follow only to a row that keeps its values", async () => {
    // A history's rows: 0 and 2 keep values, 1 only its histories. A fresh run, so the table is asked again.
    kept.flags = [1, 0, 1];
    useStore.getState().setResults(results());
    useStore.getState().setDisplay({ caseId: "PUSH|0" });
    flushSync(() => root.render(createElement(PushoverCurveDialog)));
    await settle();
    const plot = host.querySelector("svg[aria-label='Pushover curve']")!;
    expect(host.querySelector(".plot-readout")!.textContent).toBe("0, 0");
    flushSync(() => plot.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    // The readout is row 1's; the views stay at step 0, and the window says so.
    expect(host.querySelector(".plot-readout")!.textContent).toBe("10, 40");
    expect(useStore.getState().display.caseId).toBe("PUSH|0");
    expect(host.textContent).toContain("Step 1 keeps no values (only its histories): the views show step 0.");
    flushSync(() => plot.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    await settle();
    expect(useStore.getState().display.caseId).toBe("PUSH|2");
    expect(host.querySelector(".plot-readout")!.textContent).toBe("20, 50");
    expect(host.textContent).not.toContain("keeps no values");
    kept.flags = [1, 1, 1];
  });

  it("Display > Histories: a monitor against the rows' times, not turned", async () => {
    flushSync(() => root.render(createElement(PushoverCurveDialog, { mode: "histories" })));
    await settle();
    const plot = host.querySelector("svg[aria-label='Histories']")!;
    expect(plot).not.toBeNull();
    expect(host.querySelector<HTMLSelectElement>("select[aria-label='Horizontal axis']")!.selectedOptions[0].textContent).toBe("Time");
    expect(host.textContent).toContain("Time (s)");
    expect(host.textContent).toContain("tip: B UX (mm)");
    // The cursor at step 1 of PUSH: 0.1 s, 10 mm.
    expect(host.querySelector(".plot-readout")!.textContent).toBe("0.1, 10");
  });

  it("draws a curve per chosen case, each turned on its own", async () => {
    flushSync(() => root.render(createElement(PushoverCurveDialog)));
    await settle();
    const neg = host.querySelector<HTMLInputElement>("input[aria-label='Case NEG']")!;
    flushSync(() => neg.click());
    await settle();
    expect(host.querySelectorAll("svg[aria-label='Pushover curve'] path.curve")).toHaveLength(2);
    expect([...host.querySelectorAll(".plot-legend li")].map((x) => x.textContent)).toEqual(["PUSH", "NEG"]);
  });

  it("says what is missing: monitors, or cases with steps", async () => {
    useStore.getState().load({ ...model(), monitors: undefined }, "push.osab", null);
    useStore.getState().setResults(results());
    flushSync(() => root.render(createElement(PushoverCurveDialog)));
    await settle();
    expect(host.textContent).toContain("add a joint displacement and a base reaction monitor");
    useStore.getState().setResults({ ...results(), cases: [r("DEAD", {})] });
    flushSync(() => root.render(createElement(PushoverCurveDialog, { key: "again" })));
    await settle();
    expect(host.textContent).toContain("No case of these results has steps");
  });
});
