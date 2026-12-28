// @vitest-environment happy-dom
import { createElement } from "react";
import { flushSync } from "react-dom";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it } from "vitest";

import patch from "../../../../tests/benchmarks/b18_membrane_patch/model.json";
import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { normalizeModel } from "../../model/ops";
import { useStore } from "../../state/store";
import { unitFormat } from "../../units/format";
import { DisplayPanel } from "./DisplayPanel";

const get = useStore.getState;
let host: HTMLDivElement;
let root: Root;
const field = (label: "side.rangeMin" | "side.rangeMax" | "side.rangeAuto") =>
  host.querySelector<HTMLInputElement>(`input[aria-label="${t(label)}"]`)!;
const enter = (input: HTMLInputElement, text: string) => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
  flushSync(() => input.dispatchEvent(new Event("input", { bubbles: true })));
};

beforeEach(() => {
  get().load(normalizeModel(patch), "patch.osab", null);
  get().setResults({ title: "", units: { force: "kN", length: "m" }, notes: [], cases: [] });
  host = document.createElement("div");
  root = createRoot(host);
});
afterEach(() => root.unmount());

it.each([["shells", "forcePerLength"], ["deformed", "displacement"]] as const)(
  "converts both open %s contour bounds and reads the next edit in the new unit",
  (mode, quantity) => {
    const range = { min: -0.0254, max: 0.0508 };
    get().setDisplay({ mode, shellComponent: "F11", deformedContour: "UX", contourRange: range });
    flushSync(() => root.render(createElement(DisplayPanel)));
    expect(field("side.rangeMin").value).toBe(unitFormat("SI").show(range.min, quantity));
    flushSync(() => runCommand("settings.units", { system: "US" }));
    const U = unitFormat("US");
    expect(field("side.rangeMin").value).toBe(U.show(range.min, quantity));
    expect(field("side.rangeMax").value).toBe(U.show(range.max, quantity));
    expect(get().display.contourRange).toBe(range);
    enter(field("side.rangeMax"), "3");
    expect(get().display.contourRange!.min).toBeCloseTo(range.min, 10);
    expect(get().display.contourRange!.max).toBe(U.read("3", quantity));
  },
);

it("converts a partially entered range and keeps the empty bound editable", () => {
  get().setDisplay({ mode: "deformed", deformedContour: "UZ", contourRange: null });
  flushSync(() => root.render(createElement(DisplayPanel)));
  flushSync(() => field("side.rangeAuto").click());
  enter(field("side.rangeMin"), "-25.4");
  flushSync(() => runCommand("settings.units", { system: "US" }));
  expect(field("side.rangeMin").value).toBe("-1");
  expect(field("side.rangeMax").value).toBe("");
  expect(field("side.rangeMax").disabled).toBe(false);
  expect(get().display.contourRange).toBeNull();
});

it("disables Cubic curve with a reason for a large-displacement deformed case", () => {
  const m = normalizeModel(patch);
  const withLarge = {
    ...m,
    load_cases: [...m.load_cases, { id: "LARGE", loads: [{ pattern: m.load_patterns[0].id, scale: 1 }], nonlinear: { geometry: "large" as const } }],
  };
  get().load(withLarge, "large.osab", null);
  get().setResults({
    title: "",
    units: { force: "kN", length: "m" },
    notes: [],
    cases: [{ id: "LARGE", displacements: [], reactions: [], frames: [] } as never],
  });
  get().setDisplay({ mode: "deformed", caseId: "LARGE" });
  flushSync(() => root.render(createElement(DisplayPanel)));

  const labels = Array.from(host.querySelectorAll("label.check"));
  const cubicLabel = labels.find((l) => l.textContent?.includes(t("side.cubicCurve")))!;
  const cubicInput = cubicLabel.querySelector<HTMLInputElement>("input[type=checkbox]")!;
  expect(cubicInput.disabled).toBe(true);
  expect(cubicInput.checked).toBe(false);
  expect(host.textContent).toContain(t("side.cubicCurveLargeHint"));
});
