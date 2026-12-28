// Analyze > Run Log: the run's log in a window of its own, kept after the
// run: the header, each case as it ended, the notes, the conditioning section and how the run ended; saved as a
// text file (here the browser's download).

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("the run log is shown after a run and saved as a .log file", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "logged.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", x: 6 }],
      supports: [{ node: "1", fix: "fixed" }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      load_patterns: [{ id: "P", node_loads: [{ node: "2", fz: -10 }] }],
      load_cases: [{ id: "LC", loads: [{ pattern: "P", scale: 1 }] }],
    },
  );
  const item = async () => {
    await page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
    return page.getByRole("menuitem", { name: /Run Log/ });
  };
  // No run yet: nothing to show.
  await expect(await item()).toBeDisabled();
  await page.keyboard.press("Escape");

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  await (await item()).click();
  const dlg = page.getByRole("dialog", { name: "Run Log" });
  const log = dlg.getByLabel("Run Log");
  await expect(log).toContainText("equations");
  await expect(log).toContainText("case LC (linear static)");
  await expect(log).toContainText("Conditioning");
  await expect(log).toContainText("Run finished");

  const download = page.waitForEvent("download");
  await dlg.getByRole("button", { name: "Save Log…" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toMatch(/\.log$/);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});

test("nonlinear direct history shows progress lines in Run Log and Indonesian labels work", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "nl-progress.osab"),
    {
      version: 5,
      units: { force: "kN", length: "m" },
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.05, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 0, y: 0, z: 3 },
      ],
      supports: [{ node: "1", fix: "fixed" }],
      frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      masses: [{ node: "2", ux: 10 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      time_functions: [{ id: "TF", dt: 0.01, values: [0, 2, 0, 0, 0, 0] }],
      history_cases: [
        {
          id: "NL_TH",
          type: "direct",
          nonlinear: true,
          loads: [{ dir: "X", function: "TF" }],
          steps: { count: 5, dt: 0.01 },
        },
      ],
    },
  );

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });
  await page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
  await page.getByRole("menuitem", { name: /Run Log/ }).click();
  const dlg = page.getByRole("dialog", { name: "Run Log" });
  const log = dlg.getByLabel("Run Log");
  await expect(log).toContainText("NL_TH:");
  await expect(log).toContainText("iterations");
  await expect(log).toContainText("unbalance");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Switch to Indonesian and verify Run Log dialog labels.
  await page.locator(".menubar").getByRole("button", { name: "Options", exact: true }).click();
  await page.getByRole("menuitem", { name: /Preferences/ }).click();
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await page.locator(".menubar").getByRole("button", { name: "Analisis", exact: true }).click();
  await page.getByRole("menuitem", { name: /Log Analisis/ }).click();
  const idDlg = page.getByRole("dialog", { name: "Log Analisis" });
  await expect(idDlg.getByRole("button", { name: "Simpan Log…" })).toBeVisible();
  await idDlg.getByRole("button", { name: "Tutup", exact: true }).click();
});
