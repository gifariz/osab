// PIECE 3 (A2): Status Bands table in Acceptance Ratios, band colouring in Hinge States, and Indonesian labels.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

const fixtureModel = JSON.parse(
  readFileSync(fileURLToPath(new URL("../src/ui/tables/__fixtures__/acceptance-model.json", import.meta.url)), "utf8"),
);
const fixtureAcc = JSON.parse(
  readFileSync(fileURLToPath(new URL("../src/ui/tables/__fixtures__/acceptance.json", import.meta.url)), "utf8"),
);

test("status bands table matches CLI acceptance.json, colours Hinge States with legend, and translates to Indonesian", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) =>
      window.__osab!.open(
        {
          ...m,
          load_patterns: [{ id: "Dead", type: "dead", self_weight: 1 }],
          load_cases: [{ id: "Dead", type: "linear-static", loads: [{ pattern: "Dead", scale: 1 }] }],
        },
        "acceptance-bands.json",
      ),
    fixtureModel,
  );

  // Run analysis (F5) and wait for results.
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="TH1"]').first()).toBeAttached({ timeout: 60_000 });

  // Open Display > Tables > Acceptance Ratios and check the Status Bands sub-table against CLI acceptance.json.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  const bandsTable = page.getByTestId("table-acceptance-bands");
  await expect(bandsTable).toBeVisible({ timeout: 15_000 });

  const cliBands = fixtureAcc.bands[0].components;
  expect(cliBands.length).toBeGreaterThanOrEqual(4);
  const rows = bandsTable.locator("tbody tr");
  await expect(rows).toHaveCount(cliBands.length);

  // Check each component's mean and record band matches CLI acceptance.json.
  for (let i = 0; i < cliBands.length; i++) {
    const cb = cliBands[i];
    const cells = rows.nth(i).locator("td");
    await expect(cells.nth(0)).toHaveText("MEAN_SET");
    await expect(cells.nth(2)).toHaveText(cb.element);
    await expect(cells.nth(4)).toHaveText(cb.direction);
    await expect(cells.nth(5)).toHaveText(cb.sign ?? "");
    const meanBand = cb.set.find((s: { statistic: string }) => s.statistic === "mean")?.band ?? "Below IO";
    const recBand = cb.records.find((r: { case: string }) => r.case === "TH1")?.band ?? "Below IO";
    await expect(cells.nth(6)).toHaveText(meanBand);
    await expect(cells.nth(8)).toHaveText(recBand);
  }

  // Close Tables dialog.
  await page.getByRole("button", { name: "Close", exact: true }).click();

  // Switch to Display > Hinge States and pick record-set band colouring.
  await menu(page, "Display", "Hinge States");
  const select = page.getByTestId("hinge-band-select");
  await expect(select).toBeVisible({ timeout: 10_000 });
  await select.selectOption(JSON.stringify({ over: "MEAN_SET", stat: "mean" }));

  const legend = page.getByTestId("hinge-legend");
  await expect(legend).toBeVisible();
  await expect(legend).toContainText("Status bands");
  await expect(legend).toContainText("Below IO");
  await expect(legend).toContainText("IO");

  // Also switch to per-record band colouring.
  await select.selectOption(JSON.stringify({ over: "MEAN_SET", record: "TH1" }));
  await expect(legend).toContainText("Status bands");

  // Switch language to Indonesian and verify labels in side panel, legend, and Status Bands table.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.getByText("Warna menurut")).toBeVisible();
  await expect(select.locator("option").first()).toHaveText("Kasus aktif");
  await expect(legend).toContainText("Pita status");
  await expect(legend).toContainText("Di bawah IO");

  await menu(page, "Tampilkan", "Tabel");
  const chooseDlg = page.getByRole("dialog", { name: "Pilih Tabel" });
  await chooseDlg.getByLabel("Rasio Penerimaan", { exact: true }).check();
  await chooseDlg.getByRole("button", { name: "OK" }).click();
  const idBandsTable = page.getByTestId("table-acceptance-bands");
  await expect(idBandsTable).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("heading", { name: "Pita Status" })).toBeVisible();
  await expect(idBandsTable.locator("thead")).toContainText("Pita rata-rata");
  await expect(idBandsTable.locator("thead")).toContainText("Penentu rata-rata");
});
