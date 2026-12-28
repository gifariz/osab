// Define > Ground Motions and Define > Record Sets: a two-component motion in g and a
// one-component one, a record set over them, and its combinations made for the user (the mean's rule asked first).

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("ground motions, a record set and its combinations", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "records.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }, { id: "B" }],
      supports: [{ node: "B", fix: "fixed" }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
      spectrum_functions: [{ id: "MCE", points: [[0, 1], [10, 1]] }],
      time_functions: [
        { id: "A1", dt: 0.01, values: [0, 1, 0] },
        { id: "A2", dt: 0.01, values: [0, -1, 0] },
        { id: "B1", dt: 0.01, values: [0, 2, 0] },
      ],
    },
  );
  const dlg = page.getByRole("dialog");

  await menu(page, "Define", "Ground Motions");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "GM1");
  await dlg.getByLabel("First component", { exact: true }).selectOption("A1");
  await dlg.getByLabel("Second component", { exact: true }).selectOption("A2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "GM2");
  await dlg.getByLabel("First component", { exact: true }).selectOption("B1");
  await dlg.getByLabel("The functions' values are in", { exact: true }).selectOption("m/s²");
  await fill(page, "Scale (the motion's factor)", "1.5");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).ground_motions).toEqual([
    { id: "GM1", h1: "A1", h2: "A2", unit: 9.80665 },
    { id: "GM2", h1: "B1", scale: 1.5 },
  ]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Two history cases, one per motion (through the model, the form has its own test).
  await page.evaluate(() => {
    const s = window.__osab!.state();
    s.load({ ...s.model, history_cases: [1, 2].map((n) => ({ id: `TH${n}`, type: "modal" as const, loads: [{ motion: `GM${n}` }], steps: { count: 2, dt: 0.01 } })) }, "records.json", null);
  });

  await menu(page, "Define", "Record Sets");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "SET");
  await fill(page, "From period", "0.4");
  await fill(page, "To period", "4");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).record_sets).toEqual([{ id: "SET", motions: ["GM1", "GM2"], target: { function: "MCE", scale: 9.80665 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.4, 4], ratio: 0.9 }]);

  // Its combinations: the rule is asked first.
  await dlg.getByLabel("Gravity in each record's part", { exact: true }).selectOption("G");
  await fill(page, "Mean combination", "SET-mean");
  await dlg.getByRole("button", { name: "Make the combinations" }).click();
  await expect(dlg.locator(".error")).toHaveText("Choose the rule of the mean: peaks or extremes.");
  await dlg.getByLabel("Mean of", { exact: true }).selectOption("peaks");
  await dlg.getByRole("button", { name: "Make the combinations" }).click();
  const m = await state(page);
  expect(m.load_combinations.map((c) => c.id)).toEqual(["SET-TH1", "SET-TH2", "SET-mean"]);
  expect(m.load_combinations[2]).toEqual({ id: "SET-mean", type: "mean", of: "peaks", items: [{ combo: "SET-TH1", scale: 1 }, { combo: "SET-TH2", scale: 1 }] });
  expect(m.record_sets![0].mean).toBe("SET-mean");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});
