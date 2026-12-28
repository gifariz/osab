// Checks that find nothing to check: after a run the Acceptance Ratios give them their own status with the reason and
// name them above the tables, in English and Indonesian; and the form refuses what the run would refuse.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

/** Two records on a small frame with a wall, a hinge and a link; without stories. */
function nothingModel() {
  const m = JSON.parse(readFileSync(fileURLToPath(new URL("../../engine/tests/fixtures/acceptance.json", import.meta.url)), "utf8"));
  delete m.stories;
  const check = (id: string, quantity: string, more = {}) => ({ id, quantity, over: "SET-mean", statistic: "max", ...more });
  m.acceptance = {
    checks: [
      check("PARTS-CP", "components", { limit_state: "CP" }),
      check("PARTS-LS", "components", { limit_state: "LS" }),
      check("DRIFTS", "story_drift", { limit: 0.02 }),
    ],
  };
  return m;
}

test("checks with nothing to check say so with the reason, and are named above the tables", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "nothing.json"), nothingModel());
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="R1"]').first()).toBeAttached({ timeout: 60_000 });

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  const note = page.getByTestId("table-acceptance-nothing");
  await expect(note).toBeVisible({ timeout: 15_000 });
  await expect(note).toContainText("PARTS-LS (no component has a limit for LS)");
  await expect(note).toContainText("DRIFTS (the model has no stories)");
  await expect(note).not.toContainText("PARTS-CP");
  for (const id of ["table-acceptance-summary", "table-acceptance-checks"]) {
    const table = page.getByTestId(id);
    await expect(table.getByText("Nothing to check", { exact: true })).toHaveCount(2);
    await expect(table.getByText("OK", { exact: true })).toHaveCount(1);
    await expect(table.getByText("the model has no stories", { exact: true })).toHaveCount(1);
  }
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Tampilkan", "Tabel");
  const choose = page.getByRole("dialog", { name: "Pilih Tabel" });
  await choose.getByLabel("Rasio Penerimaan", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();
  await expect(note).toContainText("DRIFTS (model tidak memiliki tingkat)");
  await expect(page.getByTestId("table-acceptance-summary").getByText("Tidak ada yang diperiksa", { exact: true })).toHaveCount(2);
});

test("the form refuses a strength factor above 1 and a story without the pier's walls", async ({ page }) => {
  await openApp(page);
  const m = JSON.parse(readFileSync(fileURLToPath(new URL("../../engine/tests/fixtures/acceptance.json", import.meta.url)), "utf8"));
  await page.evaluate((model) => window.__osab!.open(model, "form.json"), m);
  await menu(page, "Define", "Acceptance");
  const form = page.getByRole("dialog", { name: "Acceptance" });
  const ok = form.getByRole("button", { name: "OK", exact: true });
  const phi = form.getByLabel("Check 3 phi");
  await phi.fill("1.2");
  await ok.click();
  await expect(form).toContainText("phi must be a number above 0 and at most 1");
  await phi.fill("0.75");
  await form.getByLabel("Check 3 pier row 1 story").selectOption("Base");
  await ok.click();
  await expect(form).toContainText("pier P1 has no wall or column at story Base");
  await form.getByLabel("Check 3 pier row 1 story").selectOption("S1");
  await ok.click();
  await expect(form).toBeHidden();
});
