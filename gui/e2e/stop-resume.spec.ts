// R2: Stop during a nonlinear direct history, Run again, and verify results equal an unstopped run's
// (monitor last value and tables), plus restart interval option and Indonesian labels.
import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

const NL_HISTORY_MODEL = {
  version: 5,
  units: { force: "kN", length: "m" },
  materials: [{ id: "S", E: 200e6, nu: 0.3, weight: 78.5 }],
  sections: [{ id: "R", A: 0.02, I22: 2e-4, I33: 2e-4, J: 2e-4 }],
  nodes: [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 0, y: 0, z: 3 },
    { id: "3", x: 1, y: 0, z: 3 },
  ],
  frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
  link_properties: [
    {
      id: "PL",
      type: "linear",
      k: { U1: 5000 },
      nonlinear: {
        U1: {
          law: "plastic",
          hysteresis: "kinematic",
          points: [
            [-0.05, -25],
            [-0.002, -10],
            [0, 0],
            [0.002, 10],
            [0.05, 25],
          ],
        },
      },
    },
  ],
  links: [{ id: "L1", type: "linear", nodes: ["3", "2"], property: "PL" }],
  supports: [
    { node: "1", fix: "fixed" },
    { node: "3", fix: "fixed" },
  ],
  masses: [{ node: "2", ux: 10, uy: 10 }],
  monitors: [{ id: "top", joint: "2", dof: "UX" }],
  load_patterns: [{ id: "DEAD", type: "dead" }],
  load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
  time_functions: [
    {
      id: "TF",
      points: [
        [0, 0],
        [0.05, 18],
        [0.1, -22],
        [0.15, 14],
        [0.2, 0],
      ],
    },
  ],
  history_cases: [
    {
      id: "NL_TH",
      type: "direct",
      nonlinear: true,
      factor: "kept",
      loads: [{ dir: "X", function: "TF" }],
      steps: { count: 20, dt: 0.01 },
      substeps: { max: 0.005, min: 1e-6 },
    },
  ],
};

test("Stop during a nonlinear history, Run again, results equal an unstopped run; restart option and Indonesian labels", async ({ page }) => {
  await openApp(page);

  // 1. Unstopped baseline run on a small nonlinear direct history.
  await page.evaluate((m) => window.__osab!.open(m, "stop-base.osab"), NL_HISTORY_MODEL);
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });

  // Read monitor history and Show Tables for NL_TH.
  const readResults = async () => {
    await menu(page, "Display", "Histories");
    const hDlg = page.getByRole("dialog");
    await expect(hDlg).toBeVisible();
    const monitorText = await hDlg.textContent();
    await hDlg.getByRole("button", { name: "Close", exact: true }).click();

    await page.keyboard.press("Control+t");
    await chooseTables(page, ["Joint Displacements"]);
    const dispTable = page.getByTestId("table-displacements");
    await expect(dispTable.locator("tbody tr").first()).toBeVisible();
    const tableText = await dispTable.textContent();
    await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
    return { monitorText, tableText };
  };
  const baseline = await readResults();

  // 2. Open a heavier copy to catch Stop mid-run, stop it, then open the same model and Run again.
  const heavy = {
    ...NL_HISTORY_MODEL,
    time_functions: [{ id: "TF", sine: { period: 0.2, cycles: 1000, amplitude: 25 } }],
    history_cases: [
      {
        ...NL_HISTORY_MODEL.history_cases[0],
        factor: "exact",
        steps: { count: 20000, dt: 0.01 },
        substeps: { max: 0.0005, min: 1e-6 },
      },
    ],
  };
  await page.evaluate((m) => window.__osab!.open(m, "stop-heavy.osab"), heavy);
  await page.keyboard.press("F5");
  const stopBtn = page.getByRole("button", { name: /Stop/ });
  await expect(stopBtn).toBeVisible({ timeout: 10_000 });
  await stopBtn.click();
  await expect(page.getByRole("status")).toContainText("Analysis stopped.", { timeout: 10_000 });

  // Run the original model after stopping and verify monitor and table match baseline.
  await page.evaluate((m) => window.__osab!.open(m, "stop-resumed.osab"), NL_HISTORY_MODEL);
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });
  const after = await readResults();
  expect(after.monitorText).toBe(baseline.monitorText);
  expect(after.tableText).toBe(baseline.tableText);

  // 3. Analysis Options: restart interval field (off by default, accepts positive number).
  await page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Run Analysis from Start" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Stop Analysis" })).toBeDisabled();
  await page.getByRole("menuitem", { name: /Analysis Options/ }).click();
  const optDlg = page.getByRole("dialog", { name: "Analysis Options" });
  const restartInput = optDlg.getByLabel("Restart point every");
  await expect(restartInput).toHaveValue("");
  await restartInput.fill("10");
  await optDlg.getByRole("button", { name: "OK", exact: true }).click();

  // Reopen to confirm persistence.
  await page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
  await page.getByRole("menuitem", { name: /Analysis Options/ }).click();
  await expect(page.getByRole("dialog", { name: "Analysis Options" }).getByLabel("Restart point every")).toHaveValue("10");
  await page.getByRole("dialog", { name: "Analysis Options" }).getByRole("button", { name: "Cancel", exact: true }).click();

  // 4. Switch to Indonesian and check labels.
  await page.locator(".menubar").getByRole("button", { name: "Options", exact: true }).click();
  await page.getByRole("menuitem", { name: /Preferences/ }).click();
  const prefDlg = page.getByRole("dialog", { name: "Preferences" });
  await prefDlg.getByLabel("Language").selectOption("id");
  await prefDlg.getByRole("button", { name: "OK", exact: true }).click();

  await page.locator(".menubar").getByRole("button", { name: "Analisis", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Jalankan Analisis dari Awal" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Hentikan Analisis" })).toBeDisabled();
  await page.getByRole("menuitem", { name: /Opsi Analisis/ }).click();
  const idOpt = page.getByRole("dialog", { name: "Opsi Analisis" });
  await expect(idOpt.getByLabel("Titik mulai ulang setiap")).toHaveValue("10");
  await idOpt.getByRole("button", { name: "Batal", exact: true }).click();
});
