// Nonlinear step 2 in the app: the forms set gap and hook laws,
// one-sided springs, nonlinear static cases (continue from, own P-Delta) and stiffness from, and make a
// nonlinear case from a combination; after a run a stopped case and what rests on it never look finished.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("the nonlinear forms set laws, one-sided springs and nonlinear cases through named edits", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "nonlinear.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }, { id: "B" }],
      supports: [{ node: "A", fix: ["ux", "uy", "rx", "ry", "rz"] }, { node: "B", fix: "fixed" }],
      springs: [{ node: "A", uz: 1000 }],
      links: [{ id: "L", type: "linear", nodes: ["B", "A"], property: "LP" }],
      link_properties: [{ id: "LP", stiffness: { U1: 4000 } }],
      load_patterns: [
        { id: "P", node_loads: [{ node: "A", fz: 7 }] },
        { id: "Q", node_loads: [{ node: "A", fz: -2 }] },
      ],
      load_cases: [{ id: "LIN", loads: [{ pattern: "P", scale: 1 }] }],
      load_combinations: [{ id: "C", type: "linear-add", items: [{ case: "LIN", scale: 1.5 }] }],
    },
  );
  const dlg = page.getByRole("dialog");

  // Joint springs: UZ compression only.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "node", id: "A" }], "replace"));
  await menu(page, "Assign", "Joint Springs");
  await dlg.getByLabel("UZ acts", { exact: true }).selectOption("compression");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  expect((await state(page)).springs).toEqual([{ node: "A", uz: 1000, one_sided: { uz: "compression" } }]);
  // The edit is one undo entry.
  await page.keyboard.press("Control+z");
  expect((await state(page)).springs).toEqual([{ node: "A", uz: 1000 }]);
  await page.keyboard.press("Control+y");
  expect((await state(page)).springs[0].one_sided).toEqual({ uz: "compression" });

  // Link property: a gap on U1; refused once U1 is fixed.
  await menu(page, "Define", "Link Properties");
  await dlg.getByLabel("Link properties", { exact: true }).selectOption("LP");
  await dlg.getByLabel("U1 in nonlinear cases", { exact: true }).selectOption("gap");
  await expect(dlg.getByRole("columnheader", { name: "Stiffness (linear cases)" })).toBeVisible();
  await fill(page, "Engaged stiffness", "9000");
  await fill(page, "Opening", "0.01");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const law = (await state(page)).link_properties![0].nonlinear!.U1! as { law: string; stiffness: number; opening?: number };
  expect(law.law).toBe("gap");
  expect(law.stiffness).toBeCloseTo(9000, 9);
  expect(law.opening).toBeCloseTo(0.01, 12);
  await dlg.getByLabel("U1 Kind", { exact: true }).selectOption("fixed");
  await expect(dlg.getByText("U1 is fixed: set it Free or Spring for a gap or hook.")).toBeVisible();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText("U1 is fixed: a gap or hook needs a direction that is not fixed (Free or Spring).")).toBeVisible();
  expect((await state(page)).link_properties![0].fixed).toBeUndefined();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // A line spring property with U2 compression only.
  await menu(page, "Define", "Line Spring Properties");
  await fill(page, "Name", "LS");
  await fill(page, "U2", "1000");
  await dlg.getByLabel("U2 acts", { exact: true }).selectOption("compression");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByLabel("Properties")).toContainText("LS");
  expect((await state(page)).line_spring_props![0].one_sided).toEqual({ u2: "compression" });
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Make a nonlinear case from the combination (LIN, a linear static case, times 1.5).
  await menu(page, "Define", "Load Combinations");
  await dlg.getByRole("button", { name: "Make Nonlinear Case", exact: true }).click();
  await expect(page.getByText(/Nonlinear static case C-NL made from combination C/)).toBeVisible();
  expect((await state(page)).load_cases.at(-1)).toEqual({ id: "C-NL", loads: [{ pattern: "P", scale: 1.5 }], nonlinear: {} });
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Load cases: N from zero; N2 continuing N with its own P-Delta; LIN on N's end stiffness (moved after N).
  await menu(page, "Define", "Load Cases");
  const addCase = async (id: string, pattern: string) => {
    await dlg.getByRole("button", { name: "Add New…" }).click();
    await dlg.getByLabel("Case type", { exact: true }).selectOption("nonlinear");
    await fill(page, "Name", id);
    await dlg.getByLabel("Load pattern 1", { exact: true }).selectOption(pattern);
  };
  await addCase("N", "P");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await addCase("N2", "Q");
  await dlg.getByLabel("Start from", { exact: true }).selectOption("N");
  await dlg.getByLabel("P-Delta", { exact: true }).selectOption("p-delta");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("LIN");
  await dlg.getByLabel("Stiffness", { exact: true }).selectOption("N");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  expect((await state(page)).load_cases).toEqual([
    { id: "C-NL", loads: [{ pattern: "P", scale: 1.5 }], nonlinear: {} },
    { id: "N", loads: [{ pattern: "P", scale: 1 }], nonlinear: {} },
    { id: "LIN", loads: [{ pattern: "P", scale: 1 }], stiffness_from: "N" },
    { id: "N2", loads: [{ pattern: "Q", scale: 1 }], nonlinear: { continue_from: "N", geometry: "p-delta" } },
  ]);
  // The type of an existing case is shown, not chosen; a case others name cannot be deleted (the form says why).
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("N");
  await expect(dlg.getByText("Nonlinear static", { exact: true })).toBeVisible();
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(dlg.locator(".error")).toHaveText("Load case N is used by load cases LIN, N2.");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});

test("a stopped nonlinear case and what rests on it never look finished", async ({ page }) => {
  await openApp(page);
  // A joint on a compression-only spring pulled up: nothing holds it, so N stops at level 0 (lift-off); N2
  // continues it, C adds it.
  await page.evaluate(
    (m) => window.__osab!.open(m, "liftoff.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }],
      supports: [{ node: "A", fix: ["ux", "uy", "rx", "ry", "rz"] }],
      springs: [{ node: "A", uz: 1000, one_sided: { uz: "compression" } }],
      load_patterns: [
        { id: "P", node_loads: [{ node: "A", fz: 7 }] },
        { id: "Q", node_loads: [{ node: "A", fz: -2 }] },
      ],
      load_cases: [
        { id: "LIN", loads: [{ pattern: "P", scale: 1 }] },
        { id: "N", loads: [{ pattern: "P", scale: 1 }], nonlinear: {} },
        { id: "N2", loads: [{ pattern: "Q", scale: 1 }], nonlinear: { continue_from: "N" } },
      ],
      load_combinations: [{ id: "C", type: "linear-add", items: [{ case: "LIN", scale: 1 }, { case: "N", scale: 1 }] }],
    },
  );
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("not every case reached its whole load");
  await expect(page.getByRole("status")).toContainText("N: Stopped at 0.00 of its load");
  const levels = await page.evaluate(() => window.__osab!.state().results!.cases.map((c) => [c.id, c.level ?? null]));
  expect(levels).toEqual([["LIN", null], ["N", 0], ["N2", 1], ["C", null]]);

  // The results picker names each case's status; the shown case says it under the picker.
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["LIN", "N (Stopped at 0.00 of its load)", "N2 (Continues N, which stopped)", "C (Adds N, which stopped)"]);
  await picker.selectOption("N");
  await expect(page.locator(".case-status")).toHaveText("Stopped at 0.00 of its load");
  await picker.selectOption("LIN");
  await expect(page.locator(".case-status")).toHaveCount(0);

  // Load Cases to Run: the same status per case.
  await menu(page, "Analyze", "Load Cases to Run");
  const run = page.getByRole("dialog");
  const status = (id: string) => run.getByRole("row").filter({ has: page.getByRole("cell", { name: id, exact: true }) }).getByRole("cell").nth(2);
  await expect(status("LIN")).toHaveText("Finished");
  await expect(status("N")).toHaveText("Stopped at 0.00 of its load");
  await expect(status("N2")).toHaveText("Continues N, which stopped");
  await expect(run.getByRole("row").filter({ has: page.getByRole("cell", { name: "N", exact: true }) }).getByRole("cell").nth(1)).toHaveText("Nonlinear static");
});
