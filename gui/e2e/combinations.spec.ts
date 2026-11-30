// Load combinations by clicking: B26's load cases are opened, its ten combinations (Linear Add, Envelope
// and SRSS, nested, negative factors) are defined in Define > Load Combinations, and every reference value is
// compared.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, fill, menu, chooseTables, openApp, comparePublic } from "./helpers";

const bench = (f: string) => benchFile("b26_load_combinations", f);

interface Combo {
  id: string;
  type: string;
  items: { case?: string; combo?: string; scale: number }[];
}

async function defineCombo(page: Page, c: Combo) {
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", c.id);
  await dlg.getByLabel("Combination type").selectOption(c.type);
  for (let i = 0; i < c.items.length; i++) {
    if (i > 0) await dlg.getByRole("button", { name: "Add Row" }).click();
    const it = c.items[i];
    await dlg.getByLabel(`Load case / combination ${i + 1}`).selectOption(it.case ? `case:${it.case}` : `combo:${it.combo}`);
    await dlg.getByLabel(`Scale factor ${i + 1}`).fill(String(it.scale));
  }
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByRole("heading", { name: `Combination ${c.id}` })).toBeVisible();
}

test("load combinations B26 defined by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("model.json");
  const combos: Combo[] = model.load_combinations;
  delete model.load_combinations;
  await page.evaluate((m) => window.__osab!.open(m, "b26.json"), model);

  await menu(page, "Define", "Load Combinations");
  for (const c of combos) await defineCombo(page, c);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/combo-dialog.png` });
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  const defined = await page.evaluate(() => window.__osab!.state().model.load_combinations);
  expect(defined).toEqual(combos);

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b26_load_combinations")).toBeGreaterThan(0);

  // Enveloped combinations appear as Max and Min in the results selector and the tables.
  // The case or combination, then Max or Min.
  await page.getByLabel("Results load case").selectOption("ENV");
  await page.getByLabel("Value", { exact: true }).selectOption("min");
  await expect.poll(() => page.evaluate(() => window.__osab!.state().display.caseId)).toBe("ENV|min");
  await menu(page, "Display", "Member Forces");
  await expect(page.getByText(/Equilibrium:/)).toHaveCount(0);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/combo-env-forces.png` });
  await menu(page, "Display", "Tables");
  // Two steps of two combinations: a Case column tells them apart, its filter keeps one.
  await chooseTables(page, ["Joint Reactions"], ["ENVL|max", "SRSS2|min"]);
  const reactions = page.getByTestId("table-reactions");
  await expect(reactions.locator("tbody tr")).toHaveCount(8);
  await page.getByRole("dialog").getByLabel("Filter Case").fill("srss2");
  await expect(reactions.locator("tbody tr")).toHaveCount(4);
  // A result with steps: the case in the Case column, Max or Min in the Step column.
  await expect(reactions.locator("tbody tr").first().locator("td").nth(0)).toHaveText("SRSS2");
  await expect(reactions.locator("tbody tr").first().locator("td").nth(1)).toHaveText("Min");
  await expect(page.getByRole("dialog")).toContainText("4 of 8 rows");
});
