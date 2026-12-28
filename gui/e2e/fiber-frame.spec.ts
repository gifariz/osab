// Fiber-frame hinge (P-M2-M3) in Define > Hinges, Assign > Frame Hinges,
// nonlinear pushover run matching CLI base moment, results tables, and Indonesian labels.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";
import { findOsabCli } from "./osabCli";

function smallColumnModel() {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    dimension: "3D",
    materials: [
      {
        id: "C30",
        type: "concrete",
        E: 25e6,
        nu: 0.2,
        fc: 30_000,
        nonlinear: { hysteresis: "concrete", points: [[-0.003, -30_000], [-0.002, -30_000], [0, 0], [0.0001, 2_000]] },
      },
      {
        id: "S500",
        type: "steel",
        E: 200e6,
        nu: 0.3,
        fy: 500_000,
        nonlinear: { hysteresis: "kinematic", points: [[-0.05, -550_000], [-0.0025, -500_000], [0, 0], [0.0025, 500_000], [0.05, 550_000]] },
      },
    ],
    sections: [
      {
        id: "COL400",
        shape: "rectangle",
        width: 0.4,
        depth: 0.4,
        material: "C30",
        A: 0.16,
        I22: (0.4 ** 4) / 12,
        I33: (0.4 ** 4) / 12,
        J: 0.0036,
      },
    ],
    area_sections: [],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    frames: [{ id: "C1", nodes: ["1", "2"], material: "C30", section: "COL400" }],
    areas: [],
    supports: [{ node: "1", fix: "fixed" }],
    load_patterns: [
      { id: "GRAV", type: "dead", self_weight: 0, node_loads: [{ node: "2", fz: -400 }], frame_loads: [], area_loads: [] },
      { id: "LAT", type: "seismic", self_weight: 0, node_loads: [{ node: "2", fx: 50 }], frame_loads: [], area_loads: [] },
    ],
    load_cases: [
      { id: "GRAV", loads: [{ pattern: "GRAV", scale: 1 }], nonlinear: {} },
      { id: "PUSH", loads: [{ pattern: "LAT", scale: 1 }], nonlinear: { continue_from: "GRAV" } },
    ],
  };
}

test("H1 Fiber-Frame Hinge: Define, Assign, Run matches CLI base moment, results tables, Indonesian", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "fiber-column.osab.json"), smallColumnModel());

  // 1. Define > Hinges: create a fiber-frame hinge definition.
  await menu(page, "Define", "Hinges");
  const dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Hinge type", { exact: true }).selectOption("fiber-frame");
  await dlg.getByLabel("Name", { exact: true }).fill("COL_FF");
  await dlg.getByLabel("Plastic hinge length", { exact: true }).fill("0.4");
  await dlg.getByLabel("Width b (local 3)", { exact: true }).fill("0.4");
  await dlg.getByLabel("Depth h (local 2)", { exact: true }).fill("0.4");
  await dlg.getByLabel("Concrete material", { exact: true }).selectOption("C30");
  await dlg.getByLabel("Steel material", { exact: true }).selectOption("S500");
  await dlg.getByLabel("Cover to bar centre", { exact: true }).fill("0.04");
  await dlg.getByLabel("One bar area", { exact: true }).fill("3.14");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByLabel("Hinge library", { exact: true })).toContainText("COL_FF");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // 2. Select C1 and Assign > Frame Hinges.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "C1" }], "replace"));
  await menu(page, "Assign", "Frame Hinges");
  const assignDlg = page.getByRole("dialog", { name: /Frame Hinges/ });
  await assignDlg.getByRole("button", { name: "Add row", exact: true }).click();
  await assignDlg.getByLabel("Property 1", { exact: true }).selectOption("COL_FF");
  await assignDlg.getByLabel("Relative distance 1", { exact: true }).fill("0.05");
  await assignDlg.getByRole("button", { name: "OK", exact: true }).click();

  // 3. Run Analysis and check PUSH results.
  await menu(page, "Analyze", "Run Analysis from Start");
  await expect
    .poll(async () => page.evaluate(() => !!window.__osab!.state().results?.cases.find((c) => c.id === "PUSH")), {
      timeout: 20_000,
    })
    .toBe(true);

  const appData = await page.evaluate(async () => {
    const s = window.__osab!.state();
    const full = await window.__osab!.allResults();
    const push = full!.cases.find((c) => c.id === "PUSH")!;
    const baseRxn = push.reactions.find((r) => r.node === "1")!;
    return {
      saved: JSON.stringify(s.model),
      baseMY: baseRxn.my,
      baseFX: baseRxn.fx,
      hasFiberRow: (push.fiber_walls?.length ?? 0) > 0,
      hasLinkRow: (push.links?.length ?? 0) > 0,
    };
  });

  expect(appData.hasFiberRow).toBe(true);
  expect(appData.hasLinkRow).toBe(true);
  expect(Math.abs(appData.baseMY)).toBeGreaterThan(100);

  // Compare base moment against CLI run of the saved file (fails if osab CLI binary is missing).
  const { bin: cli, about } = findOsabCli();
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "osab-ff-"));
  try {
    const modelPath = path.join(tmpDir, "model.osab.json");
    const outPath = path.join(tmpDir, "results.json");
    fs.writeFileSync(modelPath, appData.saved, "utf8");
    execFileSync(cli, ["solve", modelPath, "-o", outPath], { stdio: "pipe" });
    const cliResults = JSON.parse(fs.readFileSync(outPath, "utf8"));
    const cliPush = cliResults.cases.find((c: { id: string }) => c.id === "PUSH");
    const cliBaseMY = cliPush.reactions.find((r: { node: string }) => r.node === "1").my;
    expect(appData.baseMY, about).toBeCloseTo(cliBaseMY, 2);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }

  // 4. Open Display > Tables and verify Fiber Wall Strains & Link Forces show C1 (0.05).
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Fiber Wall Strains", "Link Forces"]);
  const tblDlg = page.getByRole("dialog", { name: "Tables", exact: true });
  await expect(tblDlg).toContainText("C1 (0.05)");
  await tblDlg.getByRole("button", { name: "Close", exact: true }).click();

  // 5. Switch to Indonesian and verify fiber-frame labels in Define > Sendi.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Definisi", "Sendi");
  const idDlg = page.getByRole("dialog", { name: "Sendi" });
  await idDlg.getByLabel("Pustaka sendi", { exact: true }).selectOption("def:COL_FF");
  await expect(idDlg).toContainText("Panjang sendi plastis");
  await expect(idDlg).toContainText("Selimut");
  await idDlg.getByRole("button", { name: "Tutup", exact: true }).click();
});
