// A sine wave time function from the start (8 Dec): Define > Ground Motions on a model with no time functions says
// what to do and offers Time Functions, its Add waiting for a component; a sine wave defined there (its plot drawn,
// the solver's samples); a ground motion on it; a small modal history on that motion runs.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("a sine wave, a ground motion on it and a history case that runs", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "sine-wave.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      masses: [{ node: "2", ux: 5, uy: 5 }, { node: "3", ux: 5, uy: 5 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
    },
  );
  const gm = page.getByRole("dialog", { name: "Ground Motions" });
  const tf = page.getByRole("dialog", { name: "Time Functions" });
  const model = () => page.evaluate(() => window.__osab!.state().model);

  // No time functions: the ground motion form says so, offers Time Functions, and cannot add yet.
  await menu(page, "Define", "Ground Motions");
  await expect(gm.getByText("This model has no time functions yet.", { exact: false })).toBeVisible();
  await expect(gm.getByRole("button", { name: "Add", exact: true })).toBeDisabled();
  await gm.getByRole("button", { name: "Open Time Functions" }).click();

  // A sine wave: 0.5 s, 4 cycles, 16 steps per cycle; its plot drawn as the form changes.
  await tf.getByLabel("Name", { exact: true }).fill("SINE1");
  await tf.getByLabel("Defined by", { exact: true }).selectOption("sine");
  await tf.getByLabel("Period", { exact: true }).fill("0.5");
  await tf.getByLabel("Cycles", { exact: true }).fill("4");
  await tf.getByLabel("Steps per cycle", { exact: true }).fill("16");
  await expect(tf.locator("path.curve")).toHaveCount(1);
  // By frequency: 2 Hz is the same wave.
  await tf.getByLabel("Given by", { exact: true }).selectOption("frequency");
  await expect(tf.getByLabel("Frequency", { exact: true })).toHaveValue("2");
  await tf.getByRole("button", { name: "Add", exact: true }).click();
  expect((await model()).time_functions).toEqual([
    { id: "SINE1", sine: { period: 0.5, amplitude: 1, cycles: 4, steps_per_cycle: 16, phase: 0, ramp_cycles: 0, start: 0 } },
  ]);
  await tf.getByRole("button", { name: "Close", exact: true }).click();

  // The ground motion form, still open, takes the new function as its first component.
  await expect(gm.getByText("This model has no time functions yet.", { exact: false })).toHaveCount(0);
  await gm.getByLabel("Name", { exact: true }).fill("GM1");
  await expect(gm.getByLabel("First component", { exact: true })).toHaveValue("SINE1");
  await gm.getByRole("button", { name: "Add", exact: true }).click();
  expect((await model()).ground_motions).toEqual([{ id: "GM1", h1: "SINE1", unit: 9.80665 }]);
  await gm.getByRole("button", { name: "Close", exact: true }).click();

  // A small modal history on the motion runs: its maximum among the results.
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    window.__osab!.open({ ...m, history_cases: [{ id: "TH", type: "modal", loads: [{ motion: "GM1" }], steps: { count: 80, dt: 1 / 32 } }] }, "sine-wave.json");
  });
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["TH", "DEAD"], { timeout: 60_000 });
  const steps = await page.evaluate(() => window.__osab!.state().results!.cases.filter((c) => c.id === "TH").map((c) => c.step));
  expect(steps).toContain("max");
});
