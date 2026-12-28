// Solution controls: enter accepted controls on a small nonlinear direct history
// and nonlinear static case, save JSON, run in app, compare to CLI run on the exact same saved file,
// and verify Indonesian labels.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";
import { findOsabCli } from "./osabCli";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "..", "..");

const MODEL = {
  version: 5,
  units: { force: "kN", length: "m" },
  materials: [{ id: "S", E: 200e6, nu: 0.3, weight: 0 }],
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
  monitors: [{ id: "roof", joint: "2", dof: "UX" }],
  load_patterns: [{ id: "PUSH", type: "other", node_loads: [{ node: "2", fx: 15 }] }],
  load_cases: [{ id: "NL_ST", loads: [{ pattern: "PUSH", scale: 1 }], nonlinear: {} }],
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
      id: "NL_DH",
      type: "direct",
      nonlinear: true,
      loads: [{ dir: "X", function: "TF" }],
      steps: { count: 20, dt: 0.01 },
    },
  ],
};

test("enter solution controls on direct history and nonlinear static, save, run matches CLI, and Indonesian labels", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "sol-ctrl.osab"), MODEL);

  // 1. Edit nonlinear direct history NL_DH solution controls.
  await menu(page, "Define", "Load Cases");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("NL_DH");
  await fill(page, "Smallest substep", "0.00001");
  await fill(page, "Tolerance", "0.0001");
  await dlg.getByLabel("Factorization", { exact: true }).selectOption("kept");
  await expect(dlg.getByLabel("Constant-stiffness", { exact: true })).toHaveCount(0);
  await fill(page, "Newton", "30");
  await fill(page, "Stall", "5");
  await fill(page, "Max trials", "16");
  await fill(page, "Work tolerance", "0.15");
  await dlg.getByLabel("When no balance", { exact: true }).selectOption("carry");
  await fill(page, "Unbalance limit", "0.01");
  await fill(page, "Max in a row", "10");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  // 2. Edit nonlinear static NL_ST solution controls.
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("NL_ST");
  await dlg.getByLabel("Events", { exact: true }).selectOption("off");
  await fill(page, "Balance tolerance", "0.0001");
  await fill(page, "Constant-stiffness", "6");
  await fill(page, "Newton", "25");
  await fill(page, "Stall", "4");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // 3. Save JSON via Ctrl+S and verify exact fields.
  const [download] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Control+s")]);
  const savedText = fs.readFileSync((await download.path())!, "utf8");
  const savedJson = JSON.parse(savedText);
  const dh = savedJson.history_cases.find((c: { id: string }) => c.id === "NL_DH");
  expect(dh.factor).toBe("kept");
  expect(dh.tolerance).toBe(1e-4);
  expect(dh.substeps).toEqual({ min: 1e-5 });
  expect(dh.iterations).toEqual({ newton: 30, stall: 5 });
  expect(dh.line_search).toEqual({ trials: 16, tolerance: 0.15 });
  expect(dh.on_no_balance).toEqual({ action: "carry", limit: 0.01, in_a_row: 10 });

  const st = savedJson.load_cases.find((c: { id: string }) => c.id === "NL_ST");
  expect(st.nonlinear.events).toBe("off");
  expect(st.nonlinear.tolerance).toBe(1e-4);
  expect(st.nonlinear.iterations).toEqual({ constant: 6, newton: 25, stall: 4 });

  // 4. Run in app and compare roof monitor history's last value against CLI on the same saved file.
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });

  await menu(page, "Display", "Histories");
  const hDlg = page.getByRole("dialog");
  await expect(hDlg).toContainText("roof");
  await page.evaluate(() => {
    (window as unknown as { __copied?: string }).__copied = "";
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: (s: string) => {
          (window as unknown as { __copied?: string }).__copied = s;
          return Promise.resolve();
        },
      },
      configurable: true,
    });
  });
  await hDlg.locator(".plot-copy").click();
  const copied = await page.evaluate(() => (window as unknown as { __copied?: string }).__copied ?? "");
  const lines = copied.trim().split("\n").slice(2);
  const appLastValMeters = Number(lines[lines.length - 1].split("\t")[1]) / 1000;
  await hDlg.getByRole("button", { name: "Close", exact: true }).click();

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "osab-solctrl-"));
  const modelPath = path.join(tmpDir, "model.json");
  const outDir = path.join(tmpDir, "out.results");
  try {
    fs.writeFileSync(modelPath, savedText, "utf8");
    const { bin, about } = findOsabCli();
    execFileSync(bin, ["solve", modelPath, "-o", outDir], { cwd: REPO_ROOT });
    const csv = execFileSync(bin, ["results", outDir, "history", "--case", "NL_DH"], { cwd: REPO_ROOT, encoding: "utf8" });
    const csvLines = csv.trim().split(/\r?\n/);
    const headers = csvLines[0].split(",");
    const col = headers.findIndex((h) => h.trim() === "roof");
    expect(col).toBeGreaterThanOrEqual(0);
    const cliLastVal = Number(csvLines[csvLines.length - 1].split(",")[col]);
    expect(Math.abs(appLastValMeters)).toBeGreaterThan(1e-6);
    expect(Math.abs(appLastValMeters - cliLastVal), about).toBeLessThanOrEqual(1e-12 + 1e-12 * Math.abs(cliLastVal));
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  // 5. Switch to Indonesian and check labels.
  await menu(page, "Options", "Preferences");
  const prefDlg = page.getByRole("dialog");
  await prefDlg.getByLabel("Language").selectOption("id");
  await prefDlg.getByRole("button", { name: "OK", exact: true }).click();

  await menu(page, "Definisi", "Kasus Beban");
  const idDlg = page.getByRole("dialog");
  await idDlg.getByLabel("Kasus beban", { exact: true }).selectOption("NL_DH");
  await expect(idDlg.getByLabel("Faktorisasi", { exact: true })).toHaveValue("kept");
  await expect(idDlg.getByLabel("Saat tidak seimbang", { exact: true })).toHaveValue("carry");
  await idDlg.getByLabel("Kasus beban", { exact: true }).selectOption("NL_ST");
  await expect(idDlg.getByLabel("Peristiwa", { exact: true })).toHaveValue("off");
  await expect(idDlg.getByLabel("Toleransi keseimbangan", { exact: true })).toHaveValue("0.0001");
  await idDlg.getByRole("button", { name: "Tutup", exact: true }).click();
});
