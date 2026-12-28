// The case set in the app: Define > Mass Sources adds a named source,
// Define > Load Cases adds a second modal case on it and on a nonlinear case's end, and a linear case takes the
// unstressed stiffness; deleting them brings the single forms back.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("several modal cases and mass sources through the forms", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "caseSet.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }, { id: "B" }],
      supports: [{ node: "B", fix: "fixed" }],
      load_patterns: [{ id: "DEAD", type: "dead" }, { id: "LIVE", type: "live" }],
      load_cases: [
        { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
        { id: "LIVE", loads: [{ pattern: "LIVE", scale: 1 }] },
        { id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} },
      ],
      mass_source: { loads: [{ pattern: "DEAD", scale: 1 }] },
      modal: { id: "Modal", modes: 12 },
      spectrum_functions: [{ id: "F", points: [[0, 1], [1, 1]] }],
    },
  );
  const dlg = page.getByRole("dialog");

  // Define > Mass Sources: the default source shows as "Default"; a second one is added.
  await menu(page, "Define", "Mass Sources");
  await expect(dlg.getByLabel("Mass sources", { exact: true }).locator("option")).toHaveText(["Default"]);
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "Floor");
  await dlg.getByLabel("Lateral mass only (UX, UY, RZ)", { exact: true }).uncheck();
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).mass_sources).toEqual([{ id: "Default", loads: [{ pattern: "DEAD", scale: 1 }] }, { id: "Floor", lateral_only: false }]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Define > Load Cases: a modal case on the Floor source and on G's end.
  await menu(page, "Define", "Load Cases");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("modal");
  await fill(page, "Name", "Modal-G");
  await fill(page, "Number of modes", "6");
  await dlg.getByLabel("Mass source", { exact: true }).selectOption("Floor");
  await dlg.getByLabel("Stiffness", { exact: true }).selectOption("G");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  let m = await state(page);
  expect(m.modal).toBeUndefined();
  expect(m.modal_cases).toEqual([{ id: "Modal", modes: 12 }, { id: "Modal-G", modes: 6, mass_source: "Floor", stiffness_from: "G" }]);

  // A linear case on the unstressed stiffness.
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("LIVE");
  await dlg.getByLabel("Stiffness", { exact: true }).selectOption({ label: "Unstressed (without the model's P-Delta)" });
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  m = await state(page);
  expect(m.load_cases.find((c) => c.id === "LIVE")!.stiffness).toBe("unstressed");

  // Deleting the second modal case and the unstressed stiffness, then the Floor source: the single forms again.
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("Modal-G");
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("LIVE");
  await dlg.getByLabel("Stiffness", { exact: true }).selectOption({ label: "The model's (unloaded)" });
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await menu(page, "Define", "Mass Sources");
  await dlg.getByLabel("Mass sources", { exact: true }).selectOption("Floor");
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  m = await state(page);
  expect(m.modal).toEqual({ id: "Modal", modes: 12 });
  expect(m.modal_cases).toBeUndefined();
  expect(m.mass_source).toEqual({ loads: [{ pattern: "DEAD", scale: 1 }] });
  expect(m.mass_sources).toBeUndefined();
  expect(m.load_cases.find((c) => c.id === "LIVE")!.stiffness).toBeUndefined();
});
