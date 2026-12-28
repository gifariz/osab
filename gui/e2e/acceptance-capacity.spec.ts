// Capacity checks (`quantity: "capacity"`) and capacity-list import
// (unmatched row shown, entries/assignments created, acceptance check added, Indonesian labels).

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";
import { findOsabCli } from "./osabCli";

function twoPierWallModel() {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    dimension: "3D",
    stories: [
      { id: "S1", z: 3 },
      { id: "S2", z: 6 },
    ],
    materials: [
      { id: "C30", type: "concrete", E: 25e6, nu: 0.2, weight: 24, fc: 30_000 },
      { id: "S500", type: "steel", E: 200e6, nu: 0.3, weight: 78.5, fy: 500_000 },
    ],
    sections: [],
    area_sections: [
      { id: "W250", type: "shell", thickness: 0.25, material: "C30", hinges: [{ property: "FW_RULE" }] },
    ],
    hinge_rules: [
      {
        id: "FW_RULE",
        type: "fiber-wall",
        thickness: { from: "section.thickness" },
        concrete: { from: "section.material" },
        steel: "S500",
        vertical: 0.005,
        fibers: { concrete: 6, steel: 4 },
      },
    ],
    nodes: [
      { id: "N1", x: 0, y: 0, z: 0, restraints: [true, true, true, true, true, true] },
      { id: "N2", x: 2, y: 0, z: 0, restraints: [true, true, true, true, true, true] },
      { id: "N3", x: 0, y: 0, z: 3, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N4", x: 2, y: 0, z: 3, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N5", x: 0, y: 0, z: 6, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N6", x: 2, y: 0, z: 6, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N7", x: 0, y: 4, z: 0, restraints: [true, true, true, true, true, true] },
      { id: "N8", x: 2, y: 4, z: 0, restraints: [true, true, true, true, true, true] },
      { id: "N9", x: 0, y: 4, z: 3, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N10", x: 2, y: 4, z: 3, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N11", x: 0, y: 4, z: 6, mass: [20, 20, 0, 0, 0, 0] },
      { id: "N12", x: 2, y: 4, z: 6, mass: [20, 20, 0, 0, 0, 0] },
    ],
    frames: [],
    areas: [
      { id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1" },
      { id: "A2", nodes: ["N3", "N4", "N6", "N5"], section: "W250", pier: "P1" },
      { id: "A3", nodes: ["N7", "N8", "N10", "N9"], section: "W250", pier: "P2" },
      { id: "A4", nodes: ["N9", "N10", "N12", "N11"], section: "W250", pier: "P2" },
    ],
    load_patterns: [{ id: "DEAD", type: "dead", self_weight: 0 }],
    loads: { DEAD: { nodes: [{ node: "N5", fz: -50 }, { node: "N6", fz: -50 }] } },
    load_cases: [{ id: "GRAV", type: "nonlinear_static", loads: [{ pattern: "DEAD", scale: 1 }], steps: 1 }],
    ground_motions: [{ id: "GM1", dt: 0.05, scale: 1, values: [0, 0.5, 0, -0.5, 0] }],
    history_cases: [
      {
        id: "TH1",
        type: "nonlinear_direct",
        continue_from: "GRAV",
        ground: [{ motion: "GM1", direction: "X", scale: 1 }],
        dt: 0.05,
        steps: 4,
      },
    ],
    record_sets: [{ id: "MCE", cases: ["TH1"], mean: "MCE_MEAN" }],
    load_combinations: [{ id: "MCE_MEAN", type: "mean", items: [{ case: "TH1", scale: 1 }] }],
  };
}

test("N4 Capacity checks & capacity-list import: unmatched row shown, capacity check saved, Indonesian labels", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "two-pier.osab.json"), twoPierWallModel());

  // 1. Define > Hinges > Import Capacity List… with 4 matching rows (2 distinct capacities) + 1 unmatched row
  await menu(page, "Define", "Hinges");
  const hingeDlg = page.getByRole("dialog", { name: "Hinges" });
  await hingeDlg.getByRole("button", { name: "Import Capacity List…" }).click();
  await hingeDlg.getByTestId("capacity-import-text").fill(
    "Pier\tStory\tCapacity\nP1\tS1\t500\nP1\tS2\t300\nP2\tS1\t500\nP2\tS2\t300\nP99\tS1\t200",
  );
  await hingeDlg.getByRole("button", { name: "Import", exact: true }).click();

  await expect(hingeDlg.getByTestId("capacity-import-summary")).toContainText("Matched 4 row(s)");
  await expect(hingeDlg.getByTestId("capacity-import-unmatched")).toContainText("P99");
  await expect(hingeDlg.getByTestId("capacity-import-unmatched")).toContainText("No matching pier");
  await expect(hingeDlg.getByLabel("Hinge library", { exact: true })).toContainText("V2-500");
  await expect(hingeDlg.getByLabel("Hinge library", { exact: true })).toContainText("V2-300");
  await hingeDlg.getByRole("button", { name: "Close", exact: true }).click();

  // 2. Define > Acceptance…: add a Capacity check
  await menu(page, "Define", "Acceptance");
  const accDlg = page.getByRole("dialog", { name: "Acceptance" });
  await accDlg.getByRole("button", { name: "Add Check" }).click();
  await accDlg.getByLabel("Check 1 ID").fill("V_CAP");
  await accDlg.getByLabel("Check 1 quantity").selectOption("capacity");
  await expect(accDlg.getByTestId("acc-capacity-detail-1")).toBeVisible();
  await accDlg.getByLabel("Check 1 gamma").fill("1.5");
  await accDlg.getByLabel("Check 1 phi").fill("0.75");
  await accDlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(accDlg).toBeHidden();

  // Verify model state holds the capacity check and section hinges are preserved on walls
  const saved = await page.evaluate(() => window.__osab!.state().model);
  expect(saved.acceptance?.checks?.[0]).toMatchObject({
    id: "V_CAP",
    quantity: "capacity",
    gamma: 1.5,
    phi: 0.75,
    over: "MCE_MEAN",
  });
  expect(saved.areas[0].hinges).toHaveLength(2);
  expect(saved.areas[0].hinges?.[0].property).toBe("FW_RULE");

  // 3. Indonesian labels
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Definisi", "Sendi");
  const hingeId = page.getByRole("dialog", { name: "Sendi" });
  await expect(hingeId.getByRole("button", { name: "Impor Daftar Kapasitas…" })).toBeVisible();
  await hingeId.getByRole("button", { name: "Tutup", exact: true }).click();

  await menu(page, "Definisi", "Penerimaan");
  const accId = page.getByRole("dialog", { name: "Penerimaan" });
  await expect(accId.getByLabel("Besaran pemeriksaan 1")).toContainText("Kapasitas");
  await accId.getByRole("button", { name: "Batal", exact: true }).click();
});

test("N4 CLI parity: two-pier capacity check matches force check piers ratios", async ({ page }) => {
  const { bin: cli, about } = findOsabCli();

  // Valid v5 solver model: two piers (P1, P2) x two stories (S1, S2) with gravity + nonlinear direct history.
  const solverBase = {
    version: 5,
    units: { force: "kN", length: "m" },
    stories: [
      { id: "Base", z: 0 },
      { id: "S1", z: 3 },
      { id: "S2", z: 6 },
    ],
    materials: [
      {
        id: "C30",
        type: "concrete",
        E: 25e6,
        nu: 0.2,
        weight: 24,
        fc: 30_000,
        nonlinear: {
          hysteresis: "concrete",
          points: [
            [-0.005, -20_000],
            [-0.002, -30_000],
            [0, 0],
            [0.0001, 2_500],
            [0.001, 0],
          ],
        },
      },
      {
        id: "S500",
        type: "steel",
        E: 200e6,
        nu: 0.3,
        weight: 78.5,
        fy: 500_000,
        nonlinear: {
          hysteresis: "kinematic",
          points: [
            [-0.05, -550_000],
            [-0.0025, -500_000],
            [0, 0],
            [0.0025, 500_000],
            [0.05, 550_000],
          ],
        },
      },
    ],
    sections: [],
    area_sections: [
      {
        id: "W250",
        type: "shell-thin",
        thickness: 0.25,
        material: "C30",
        property_type: "wall",
        hinges: [{ property: "FW_RULE" }],
      },
    ],
    hinge_rules: [
      {
        id: "FW_RULE",
        type: "fiber-wall",
        thickness: { from: "section" },
        concrete: { from: "section" },
        steel: "S500",
        vertical: 0.005,
      },
    ],
    nodes: [
      { id: "N1", x: 0, y: 0, z: 0 },
      { id: "N2", x: 2, y: 0, z: 0 },
      { id: "N3", x: 0, y: 0, z: 3 },
      { id: "N4", x: 2, y: 0, z: 3 },
      { id: "N5", x: 0, y: 0, z: 6 },
      { id: "N6", x: 2, y: 0, z: 6 },
      { id: "N7", x: 0, y: 4, z: 0 },
      { id: "N8", x: 2, y: 4, z: 0 },
      { id: "N9", x: 0, y: 4, z: 3 },
      { id: "N10", x: 2, y: 4, z: 3 },
      { id: "N11", x: 0, y: 4, z: 6 },
      { id: "N12", x: 2, y: 4, z: 6 },
    ],
    frames: [],
    areas: [
      { id: "A1", nodes: ["N1", "N2", "N4", "N3"], section: "W250", pier: "P1" },
      { id: "A2", nodes: ["N3", "N4", "N6", "N5"], section: "W250", pier: "P1" },
      { id: "A3", nodes: ["N7", "N8", "N10", "N9"], section: "W250", pier: "P2" },
      { id: "A4", nodes: ["N9", "N10", "N12", "N11"], section: "W250", pier: "P2" },
    ],
    load_patterns: [
      {
        id: "DEAD",
        type: "dead",
        self_weight: 1.0,
        node_loads: [
          { node: "N5", fz: -50 },
          { node: "N6", fz: -50 },
          { node: "N11", fz: -50 },
          { node: "N12", fz: -50 },
        ],
        frame_loads: [],
        area_loads: [],
      },
    ],
    load_cases: [{ id: "GRAV", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }],
    spectrum_functions: [{ id: "SP", damping: 0.05, points: [[0.0, 1.0], [2.0, 1.0]] }],
    time_functions: [{ id: "TF1", points: [[0, 0], [0.05, 5], [0.1, 5], [0.15, 0]] }],
    ground_motions: [{ id: "GM1", h1: "TF1", unit: 1.0, scale: 1.0 }],
    history_cases: [
      {
        id: "TH1",
        type: "direct",
        nonlinear: true,
        continue_from: "GRAV",
        loads: [{ motion: "GM1" }],
        steps: { count: 8, dt: 0.02 },
      },
    ],
    load_combinations: [{ id: "MCE_MEAN", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }] }],
    record_sets: [{ id: "MCE", motions: ["GM1"], target: { function: "SP", scale: 1 }, spectrum: "maximum-direction", damping: 0.05, periods: [0.2, 2.0], ratio: 0.9, mean: "MCE_MEAN" }],
    supports: [
      { node: "N1", fix: "fixed" },
      { node: "N2", fix: "fixed" },
      { node: "N7", fix: "fixed" },
      { node: "N8", fix: "fixed" },
    ],
    pier_labels: [{ id: "P1" }, { id: "P2" }],
  };

  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "two-pier-parity.osab.json"), solverBase);

  // Import capacity list via the UI and add V_CAP acceptance check.
  await menu(page, "Define", "Hinges");
  const hingeDlg = page.getByRole("dialog", { name: "Hinges" });
  await hingeDlg.getByRole("button", { name: "Import Capacity List…" }).click();
  await hingeDlg.getByTestId("capacity-import-text").fill(
    "P1\tS1\t500\nP1\tS2\t300\nP2\tS1\t500\nP2\tS2\t300",
  );
  await hingeDlg.getByRole("button", { name: "Import", exact: true }).click();
  await expect(hingeDlg.getByTestId("capacity-import-summary")).toContainText("Matched 4 row(s)");
  await hingeDlg.getByRole("button", { name: "Close", exact: true }).click();

  await menu(page, "Define", "Acceptance");
  const accDlg = page.getByRole("dialog", { name: "Acceptance" });
  await accDlg.getByRole("button", { name: "Add Check" }).click();
  await accDlg.getByLabel("Check 1 ID").fill("V_CAP");
  await accDlg.getByLabel("Check 1 quantity").selectOption("capacity");
  await accDlg.getByLabel("Check 1 gamma").fill("1.5");
  await accDlg.getByLabel("Check 1 phi").fill("0.75");
  await accDlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(accDlg).toBeHidden();

  const modelCap = await page.evaluate(() => ({ ...window.__osab!.state().model, file_format: 5 }));
  const modelForce = {
    ...solverBase,
    file_format: 5,
    acceptance: {
      checks: [
        {
          id: "V_FORCE",
          quantity: "force",
          force: "V2",
          at: "bottom",
          gamma: 1.5,
          phi: 0.75,
          factor_on: "earthquake",
          piers: [
            { pier: "P1", story: "S1", capacity: 500 },
            { pier: "P1", story: "S2", capacity: 300 },
            { pier: "P2", story: "S1", capacity: 500 },
            { pier: "P2", story: "S2", capacity: 300 },
          ],
          over: "MCE_MEAN",
          statistic: "mean",
        },
      ],
    },
  };

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "osab-cap-parity-"));
  try {
    const capFile = path.join(tmpDir, "cap.osab.json");
    const forceFile = path.join(tmpDir, "force.osab.json");
    const capOut = path.join(tmpDir, "cap.results");
    const forceOut = path.join(tmpDir, "force.results");
    const capAccFile = path.join(tmpDir, "cap-acc.json");
    const forceAccFile = path.join(tmpDir, "force-acc.json");
    fs.writeFileSync(capFile, JSON.stringify(modelCap, null, 2));
    fs.writeFileSync(forceFile, JSON.stringify(modelForce, null, 2));

    execFileSync(cli, ["solve", capFile, "-o", capOut], { encoding: "utf8", timeout: 60_000 });
    execFileSync(cli, ["solve", forceFile, "-o", forceOut], { encoding: "utf8", timeout: 60_000 });
    execFileSync(cli, ["results", capOut, "acceptance", "-o", capAccFile], { encoding: "utf8", timeout: 60_000 });
    execFileSync(cli, ["results", forceOut, "acceptance", "-o", forceAccFile], { encoding: "utf8", timeout: 60_000 });

    const capAcc = JSON.parse(fs.readFileSync(capAccFile, "utf8")) as {
      checks?: { forces?: { element: string; story: string; usage_ratio: number; demand: number; capacity: number; property?: string }[] }[];
    };
    const forceAcc = JSON.parse(fs.readFileSync(forceAccFile, "utf8")) as {
      checks?: { forces?: { element: string; story: string; usage_ratio: number; demand: number; capacity: number; property?: string }[] }[];
    };

    const capRows = capAcc.checks?.[0]?.forces ?? [];
    const forceRows = forceAcc.checks?.[0]?.forces ?? [];
    expect(capRows, about).toHaveLength(4);
    expect(forceRows, about).toHaveLength(4);

    for (const fr of forceRows) {
      const cr = capRows.find((r) => r.element === fr.element && r.story === fr.story);
      expect(cr).toBeDefined();
      expect(cr!.usage_ratio).toBeGreaterThan(0);
      expect(cr!.usage_ratio).toBeCloseTo(fr.usage_ratio, 6);
      expect(cr!.demand).toBeCloseTo(fr.demand, 6);
      expect(cr!.capacity).toBeCloseTo(fr.capacity, 6);
      expect(cr!.property).toBeTruthy();
      expect(fr.property).toBeUndefined();
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
