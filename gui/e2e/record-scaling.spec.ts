// The scaling of a record set, with the solver's record spectrum: two short motions
// (one a pair) under a flat target; the spectra drawn on log periods, the factors found and written into the
// motions, after which the check line says the set's mean is not below the ratio times the target.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("scaling a record set with the records' spectra", async ({ page }) => {
  await openApp(page);
  const wave = (f: number, a: number) => Array.from({ length: 400 }, (_, i) => a * Math.sin(2 * Math.PI * f * i * 0.01) * Math.exp(-i * 0.005));
  await page.evaluate(
    (m) => window.__osab!.open(m, "scaling.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A" }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      spectrum_functions: [{ id: "T", points: [[0, 0.5], [10, 0.5]] }],
      time_functions: [
        { id: "A1", dt: 0.01, values: wave(2, 0.2) },
        { id: "A2", dt: 0.01, values: wave(1.3, 0.15) },
        { id: "B1", dt: 0.01, values: wave(0.8, 0.3) },
      ],
      ground_motions: [{ id: "GM1", h1: "A1", h2: "A2", unit: 9.80665 }, { id: "GM2", h1: "B1", unit: 9.80665 }],
      record_sets: [{ id: "SET", motions: ["GM1", "GM2"], target: { function: "T", scale: 9.80665 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.2, 2], ratio: 0.9 }],
    },
  );
  await menu(page, "Define", "Record Sets");
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Compute the spectra" }).click();
  const plot = dlg.getByRole("img", { name: "The records' spectra and the target" });
  await expect(plot.locator("path.curve")).toHaveCount(5);
  await expect(dlg).toContainText("Period (s)");
  await expect(dlg.getByText(/^With the factors found: the set's mean is not below 0.9 × the target between 0.2 s and 2 s \(lowest: 0.9 × the target at /)).toBeVisible();
  await dlg.getByRole("button", { name: "Write the factors into the motions" }).click();
  const scales = (await state(page)).ground_motions!.map((g) => g.scale);
  expect(scales.every((s) => typeof s === "number" && s > 0 && s !== 1)).toBe(true);
  await expect(dlg.getByText(/^With the factors now: the set's mean is not below 0.9/)).toBeVisible();
  // One factor for the set: both motions get the same factor.
  await dlg.getByLabel("Factors", { exact: true }).selectOption("set");
  await dlg.getByRole("button", { name: "Write the factors into the motions" }).click();
  const one = (await state(page)).ground_motions!.map((g) => g.scale);
  expect(one[0]).toBe(one[1]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});
