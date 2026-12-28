// PIECE 3 (C7): Carried-substep lines in Acceptance Ratios (banner, Summary, Drifts, Components, Records) and Indonesian labels.

import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

const CARRIED_MODEL = {
  version: 5,
  units: { force: "kN", length: "m" },
  limit_states: [{ id: "IO" }, { id: "LS" }],
  materials: [{ id: "C", E: 30e6, nu: 0.2, weight: 0.0 }],
  sections: [{ id: "S", A: 0.04, I22: 1e-4, I33: 1e-4, As2: 0.03, As3: 0.03, J: 1e-4 }],
  nodes: [
    { id: "base", x: 0.0, y: 0.0, z: 0.0 },
    { id: "roof", x: 0.0, y: 0.0, z: 4.0 },
    { id: "anchor", x: 1.0, y: 0.0, z: 4.0 },
  ],
  stories: [
    { id: "Base", z: 0.0 },
    { id: "S1", z: 4.0 },
  ],
  frames: [{ id: "col", type: "frame", nodes: ["base", "roof"], material: "C", section: "S" }],
  link_properties: [
    {
      id: "KIN",
      stiffness: { U1: 2000.0 },
      nonlinear: {
        U1: {
          law: "plastic",
          hysteresis: "kinematic",
          points: [[-0.02, -30.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.02, 30.0]],
          limits: { IO: 0.01, LS: 0.03 },
        },
      },
    },
  ],
  links: [{ id: "L1", type: "linear", nodes: ["anchor", "roof"], property: "KIN" }],
  supports: [
    { node: "base", fix: "fixed" },
    { node: "anchor", fix: "fixed" },
    { node: "roof", fix: ["uy", "uz", "rx", "ry", "rz"] },
  ],
  masses: [{ node: "roof", ux: 20.0 }],
  mass_source: { elements: false, joint_masses: true, lateral_only: true, lump_at_stories: false },
  load_patterns: [
    { id: "GRAV_PAT", type: "dead", node_loads: [{ node: "roof", fx: 5.0 }], frame_loads: [], self_weight: 0.0 },
    { id: "LAT", type: "seismic", node_loads: [{ node: "roof", fx: 80.0 }], frame_loads: [], self_weight: 0.0 },
  ],
  load_cases: [{ id: "GRAV", loads: [{ pattern: "GRAV_PAT", scale: 1.0 }], nonlinear: {} }],
  spectrum_functions: [{ id: "TARGET", damping: 0.05, points: [[0.0, 1.0], [4.0, 1.0]] }],
  time_functions: [{ id: "PULSE", points: [[0.0, 0.0], [0.05, 1.0], [0.15, 0.4], [0.3, 0.0]] }],
  ground_motions: [
    { id: "GM1", h1: "PULSE" },
    { id: "GM2", h1: "PULSE" },
  ],
  history_cases: [
    {
      id: "EQ1",
      type: "direct",
      nonlinear: true,
      continue_from: "GRAV",
      steps: { count: 6, dt: 0.05 },
      substeps: { max: 0.05, min: 0.05 },
      tolerance: 1e-12,
      factor: "kept",
      iterations: { newton: 1 },
      on_no_balance: { action: "carry", limit: 1.0, in_a_row: 20 },
      loads: [{ pattern: "LAT", function: "PULSE", scale: 1.0 }],
    },
    {
      id: "EQ2",
      type: "direct",
      nonlinear: true,
      continue_from: "GRAV",
      steps: { count: 6, dt: 0.05 },
      substeps: { max: 0.05, min: 0.05 },
      loads: [{ pattern: "LAT", function: "PULSE", scale: 0.05 }],
    },
  ],
  load_combinations: [
    {
      id: "REC",
      type: "mean",
      of: "peaks",
      items: [
        { case: "EQ1", scale: 1.0 },
        { case: "EQ2", scale: 1.0 },
      ],
    },
  ],
  record_sets: [{ id: "RS", target: { function: "TARGET", scale: 1.0 }, periods: [0.2, 2.0], motions: ["GM1", "GM2"], mean: "REC" }],
  acceptance: {
    checks: [
      { id: "DRIFT", quantity: "story_drift", over: "REC", statistic: "max", limit: 0.02 },
      { id: "COMP", quantity: "components", over: "REC", statistic: "max", limit_state: "IO" },
    ],
  },
};

test("acceptance views show carried-substep banner and columns for carried records, and translate to Indonesian", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "carried.json"), CARRIED_MODEL);

  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="EQ1"]').first()).toBeAttached({ timeout: 60_000 });

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);

  const banner = page.getByTestId("table-acceptance-carried");
  await expect(banner).toBeVisible({ timeout: 15_000 });
  await expect(banner).toContainText("Substeps carried without balance:");
  await expect(banner).toContainText("EQ1:");
  await expect(banner).not.toContainText("EQ2:");

  const recTable = page.getByTestId("table-acceptance-records");
  await expect(recTable.locator("thead")).toContainText("Carried");
  await expect(recTable.locator("thead")).toContainText("Largest unbalance");
  await expect(recTable.locator("thead")).toContainText("Energy error");

  const summaryTable = page.getByTestId("table-acceptance-summary");
  await expect(summaryTable.locator("thead")).toContainText("Carried");

  const driftTable = page.getByTestId("table-acceptance-drifts");
  await expect(driftTable.locator("thead")).toContainText("Carried");

  const compTable = page.getByTestId("table-acceptance-components");
  await expect(compTable.locator("thead")).toContainText("Carried");

  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // Switch to Indonesian and verify labels.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Tampilkan", "Tabel");
  const chooseDlg = page.getByRole("dialog", { name: "Pilih Tabel" });
  await chooseDlg.getByLabel("Rasio Penerimaan", { exact: true }).check();
  await chooseDlg.getByRole("button", { name: "OK" }).click();

  await expect(page.getByTestId("table-acceptance-carried")).toContainText("Sublangkah dibawa tanpa keseimbangan:");
  await expect(page.getByTestId("table-acceptance-records").locator("thead")).toContainText("Dibawa");
  await expect(page.getByTestId("table-acceptance-records").locator("thead")).toContainText("Ketidakseimbangan terbesar");
  await expect(page.getByTestId("table-acceptance-records").locator("thead")).toContainText("Galat energi");
});
