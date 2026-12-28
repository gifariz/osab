// A3 force-controlled acceptance checks & A4 summary e2e:
// enter a two-pier force check in Define > Acceptance (via spreadsheet paste),
// run analysis, verify Acceptance Ratios tables match the engine CLI acceptance.json,
// and check Indonesian labels.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

const fixturesDir = fileURLToPath(new URL("../src/ui/tables/__fixtures__", import.meta.url));
const fixtureModel = JSON.parse(readFileSync(resolve(fixturesDir, "acceptance-force-model.json"), "utf8"));
const fixtureAcc = JSON.parse(readFileSync(resolve(fixturesDir, "acceptance-force.json"), "utf8"));

test("enter two-pier force check, run, match CLI acceptance.json, and check Indonesian labels", async ({ page }) => {
  // Start with the same model minus acceptance checks, so the user enters CHK_SHEAR through the dialog.
  const startModel = {
    ...fixtureModel,
    acceptance: {
      checks: fixtureModel.acceptance.checks.filter((c: { id: string }) => c.id !== "CHK_SHEAR"),
    },
  };

  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "force-check.json"), startModel);

  // Open Define > Acceptance and add CHK_SHEAR with a pasted two-pier list.
  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await expect(dlg).toBeVisible();

  await dlg.getByRole("button", { name: "Add Check" }).click();
  await dlg.getByLabel("Check 2 ID").fill("CHK_SHEAR");
  await dlg.getByLabel("Check 2 quantity").selectOption("force");
  await dlg.getByLabel("Check 2 over").selectOption("MEAN_SET");
  await dlg.getByLabel("Check 2 statistic").selectOption("mean");

  const detail = dlg.getByTestId("acc-force-detail-2");
  await expect(detail).toBeVisible();
  await dlg.getByLabel("Check 2 force").selectOption("V2");
  await dlg.getByLabel("Check 2 cut location").selectOption("bottom");
  await dlg.getByLabel("Check 2 gamma").fill("1.3");
  await dlg.getByLabel("Check 2 phi").fill("0.75");
  await dlg.getByLabel("Check 2 factor on").selectOption("earthquake");

  // Paste two-pier list from spreadsheet (with header row).
  await detail.getByRole("button", { name: "Paste rows" }).click();
  await dlg.getByLabel("Check 2 paste pier rows").fill("Pier\tStory\tCapacity\nP1\tS1\t120\nP2\tS1\t150");
  await detail.getByRole("button", { name: "Add pasted rows" }).click();

  const pierRows = dlg.getByTestId("acc-force-piers-2").locator("tbody tr");
  await expect(pierRows).toHaveCount(2);

  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).not.toBeVisible();

  // Run analysis.
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });

  // Open Display > Show Tables > Acceptance Ratios.
  await page.keyboard.press("Control+t");
  await chooseTables(page, ["Acceptance Ratios"]);

  const forcesTbl = page.getByTestId("table-acceptance-forces");
  await expect(forcesTbl).toBeVisible({ timeout: 30_000 });
  const forceRows = forcesTbl.locator("tbody tr");
  await expect(forceRows).toHaveCount(2);

  // Match P1 and P2 demand & usage_ratio against CLI acceptance-force.json.
  const cliShear = fixtureAcc.checks.find((c: { id: string }) => c.id === "CHK_SHEAR");
  expect(cliShear).toBeTruthy();

  const row0Cells = await forceRows.nth(0).locator("td").allInnerTexts();
  const row1Cells = await forceRows.nth(1).locator("td").allInnerTexts();
  expect(row0Cells[0]).toBe("CHK_SHEAR");
  expect(row0Cells[2]).toBe("P1");
  expect(row0Cells[5]).toBe("V2");
  expect(Number(row0Cells[7])).toBeCloseTo(cliShear.forces[0].demand, 2);
  expect(Number(row0Cells[10])).toBeCloseTo(cliShear.forces[0].usage_ratio, 3);

  expect(row1Cells[2]).toBe("P2");
  expect(Number(row1Cells[7])).toBeCloseTo(cliShear.forces[1].demand, 2);
  expect(Number(row1Cells[10])).toBeCloseTo(cliShear.forces[1].usage_ratio, 3);

  // Verify A4 Summary, Drift Profiles, and Records tables match CLI summary.
  const summaryTbl = page.getByTestId("table-acceptance-summary");
  await expect(summaryTbl).toBeVisible();
  await expect(summaryTbl.locator("tbody tr")).toHaveCount(2);
  await expect(summaryTbl).toContainText("CHK_SHEAR");
  await expect(summaryTbl).toContainText("CHK_DRIFT");

  const dpTbl = page.getByTestId("table-acceptance-drift-profiles");
  await expect(dpTbl).toBeVisible();
  await expect(dpTbl.locator("thead")).toContainText("TH1");

  const recTbl = page.getByTestId("table-acceptance-records");
  await expect(recTbl).toBeVisible();
  await expect(recTbl.locator("tbody tr")).toHaveCount(1);
  await expect(recTbl).toContainText("TH1");
  await expect(recTbl).toContainText("Yes");

  // Close tables, switch to Indonesian via Options > Preferences, and verify Indonesian labels in dialog and tables.
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Definisi", "Penerimaan");
  const idDlg = page.getByRole("dialog", { name: "Penerimaan", exact: true });
  await expect(idDlg).toBeVisible();
  await expect(idDlg.getByTestId("acc-force-detail-2")).toContainText("Pilar");
  await expect(idDlg.getByTestId("acc-force-detail-2")).toContainText("Tempel baris");
  await idDlg.getByRole("button", { name: "Batal" }).click();

  await menu(page, "Tampilkan", "Tabel");
  const chooseDlg = page.getByRole("dialog", { name: "Pilih Tabel" });
  await chooseDlg.getByLabel("Rasio Penerimaan", { exact: true }).check();
  await chooseDlg.getByRole("button", { name: "OK" }).click();
  await expect(page.getByRole("heading", { name: "Ringkasan" })).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("heading", { name: "Pemeriksaan Gaya" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Rekaman" })).toBeVisible();
});
