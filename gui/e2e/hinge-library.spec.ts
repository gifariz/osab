// Define > Hinges (definitions, rules, generated entries), Assign > Area > Area Hinges,
// Select Objects, object properties with read-only inspect & as-applied fiber table, Copy as Editable,
// Display > Tables (Generated Hinges & Hinge Assignments), and Indonesian labels.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";
import { findOsabCli } from "./osabCli";

function wallLibraryModel() {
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
        nonlinear: { hysteresis: "concrete", points: [[-0.003, -30_000], [-0.002, -30_000], [0, 0], [0.0001, 2000]] },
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
    sections: [{ id: "B1", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3 }],
    area_sections: [
      { id: "W200", type: "shell-thin", material: "C30", thickness: 0.2, property_type: "wall" },
      { id: "W300", type: "shell-thin", material: "C30", thickness: 0.3, property_type: "wall" },
    ],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 3, y: 0, z: 0 },
      { id: "3", x: 3, y: 0, z: 3 },
      { id: "4", x: 0, y: 0, z: 3 },
      { id: "5", x: 6, y: 0, z: 0 },
      { id: "6", x: 6, y: 0, z: 3 },
    ],
    frames: [],
    areas: [
      { id: "A1", nodes: ["1", "2", "3", "4"], section: "W200" },
      { id: "A2", nodes: ["2", "5", "6", "3"], section: "W200" },
      { id: "A3", nodes: ["1", "2", "3", "4"], section: "W300" },
    ],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: "fixed" },
      { node: "5", fix: "fixed" },
    ],
    load_patterns: [{ id: "DEAD", type: "dead", self_weight: 1, node_loads: [], frame_loads: [], area_loads: [] }],
    load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
  };
}

test("N3 Hinge Library: Define > Hinges, rules, generated entries, Assign, inspect, copy as editable, tables, Indonesian", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "hinge-library.osab.json"), wallLibraryModel());

  // 1. Define > Hinges: add a capacity-only V2 definition and a fiber-wall rule.
  await menu(page, "Define", "Hinges");
  let dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Behaviour", { exact: true }).selectOption("capacity");
  await dlg.getByLabel("Name", { exact: true }).fill("SH-1500");
  await dlg.getByLabel("Direction", { exact: true }).selectOption("V2");
  await dlg.getByLabel("Capacity (lower-bound / specified)", { exact: true }).fill("1500");
  await dlg.getByLabel("Checked over", { exact: true }).selectOption("pier");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  await dlg.getByRole("button", { name: "Add Rule…", exact: true }).click();
  await dlg.getByLabel("Name", { exact: true }).fill("FW");
  await dlg.getByLabel("Steel material", { exact: true }).selectOption("S500");
  await dlg.getByLabel("Vertical rebar ratio", { exact: true }).fill("0.005");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // 2. Select A1, A2, A3 and Assign > Area > Area Hinges (FW + SH-1500).
  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "A1" }, { kind: "area", id: "A2" }, { kind: "area", id: "A3" }], "replace"));
  await menu(page, "Assign", "Area Hinges");
  const assignDlg = page.getByRole("dialog", { name: "Area Hinges (3)" });
  await assignDlg.getByRole("button", { name: "Add row", exact: true }).click();
  await assignDlg.getByLabel("Hinge definition / rule 1", { exact: true }).selectOption("FW");
  await assignDlg.getByRole("button", { name: "Add row", exact: true }).click();
  await assignDlg.getByLabel("Hinge definition / rule 2", { exact: true }).selectOption("SH-1500");
  await assignDlg.getByRole("button", { name: "OK", exact: true }).click();

  // 3. Reopen Define > Hinges: verify generated entries, Select Objects, and Copy as Editable.
  await menu(page, "Define", "Hinges");
  dlg = page.getByRole("dialog", { name: "Hinges" });
  const list = dlg.getByLabel("Hinge library", { exact: true });
  await list.selectOption("gen:FW (t 0.2, c C30)");
  await expect(dlg.getByTestId("generated-hinge-view")).toContainText("Used by 2 object(s)");
  await expect(dlg.getByTestId("generated-hinge-view")).toContainText("section W200");

  // Select objects using this generated entry -> selects A1 and A2.
  await dlg.getByTestId("generated-hinge-view").getByRole("button", { name: "Select Objects (2)" }).click();
  const selAreas = await page.evaluate(() => window.__osab!.state().selection.areas);
  expect(selAreas).toEqual(["A1", "A2"]);

  // Copy as editable for A2 only (uncheck A1).
  await dlg.getByLabel("New definition name", { exact: true }).fill("FW_A2");
  await dlg.getByTestId("generated-hinge-view").getByLabel("A1", { exact: true }).uncheck();
  await dlg.getByRole("button", { name: "Copy as Editable", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // 4. Select A1 and inspect its hinge in Object Properties -> read-only dialog with sources & as-applied fibers.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "A1" }], "replace"));
  await expect(page.locator(".props")).toContainText("FW → FW (t 0.2, c C30)");
  await page.evaluate(() => window.__osab!.state().openDialog("hingeInspect", "area:A1:FW"));
  const inspect = page.getByTestId("hinge-inspect-dialog");
  await expect(inspect.getByTestId("hinge-inspect-sources")).toContainText("section W200");
  await expect(inspect.getByTestId("hinge-applied-fibers").locator("tbody tr")).toHaveCount(13);
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // 5. Display > Tables: Generated Hinges & Hinge Assignments.
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Generated Hinges", { exact: true }).check();
  await choose.getByLabel("Hinge Assignments", { exact: true }).check();
  await choose.getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("FW (t 0.2, c C30)");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // 6. Rule without concrete shows solver refusal ("give the concrete material") in Define > Hinges, properties, and inspect.
  const brokenModel = {
    ...wallLibraryModel(),
    hinge_rules: [
      {
        id: "FW_BAD",
        type: "fiber-wall",
        layout: "even",
        thickness: { from: "section" },
        vertical: 0.005,
        strips: { concrete: 7, steel: 6 },
        steel: "S500",
        bars_out_of_concrete: true,
      },
    ],
    areas: [
      { id: "A1", nodes: ["1", "2", "3", "4"], section: "W200", hinges: [{ property: "FW_BAD" }] },
    ],
  };
  await page.evaluate((m) => window.__osab!.open(m, "hinge-refusal.osab.json"), brokenModel);
  await menu(page, "Define", "Hinges");
  dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Hinge library", { exact: true }).selectOption("rule:FW_BAD");
  await expect(dlg.getByTestId("hinge-refusal")).toContainText("give the concrete material");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "A1" }], "replace"));
  await expect(page.locator(".props")).toContainText("give the concrete material");
  await page.evaluate(() => window.__osab!.state().openDialog("hingeInspect", "area:A1:FW_BAD"));
  await expect(page.getByTestId("hinge-inspect-dialog").getByTestId("hinge-refusal")).toContainText("give the concrete material");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // 7. Indonesian labels (including refusal label).
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator(".props")).toContainText("Ditolak");
  await menu(page, "Definisi", "Sendi");
  dlg = page.getByRole("dialog", { name: "Sendi" });
  await expect(dlg.getByRole("button", { name: "Tambah Aturan…", exact: true })).toBeVisible();
  await dlg.getByRole("button", { name: "Tutup", exact: true }).click();
});

test("N7 Old wall_reinforcement models: library view, Assign converts in one undo step, Undo restores, Indonesian", async ({ page }) => {
  await openApp(page);
  const oldModel = {
    version: 4,
    units: { force: "kN", length: "m" },
    dimension: "3D",
    materials: [
      {
        id: "C30",
        type: "concrete",
        E: 25e6,
        nu: 0.2,
        fc: 30000,
        nonlinear: { hysteresis: "concrete", points: [[-0.003, -30000], [-0.002, -30000], [0, 0], [0.0001, 2000]] },
      },
      {
        id: "S500",
        type: "steel",
        E: 200e6,
        nu: 0.3,
        fy: 500000,
        nonlinear: { hysteresis: "kinematic", points: [[-0.05, -550000], [-0.0025, -500000], [0, 0], [0.0025, 500000], [0.05, 550000]] },
      },
    ],
    sections: [],
    area_sections: [
      {
        id: "W200",
        type: "shell-thin",
        material: "C30",
        thickness: 0.2,
        property_type: "wall",
        wall_reinforcement: { vertical: 0.005, concrete: "C30", steel: "S500" },
      },
    ],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 3, y: 0, z: 0 },
      { id: "3", x: 3, y: 0, z: 3 },
      { id: "4", x: 0, y: 0, z: 3 },
      { id: "5", x: 6, y: 0, z: 0 },
      { id: "6", x: 6, y: 0, z: 3 },
    ],
    frames: [],
    areas: [
      { id: "A1", nodes: ["1", "2", "3", "4"], section: "W200" },
      { id: "A2", nodes: ["2", "5", "6", "3"], section: "W200", wall_reinforcement: { vertical: 0.008 } },
    ],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: "fixed" },
      { node: "5", fix: "fixed" },
    ],
    load_patterns: [],
    load_cases: [],
  };
  await page.evaluate((m) => window.__osab!.open(m, "old-walls.osab.json"), oldModel);

  // 1. Define > Hinges shows migrated rules and generated entries without mutating the model.
  await menu(page, "Define", "Hinges");
  let dlg = page.getByRole("dialog", { name: "Hinges" });
  const list = dlg.getByLabel("Hinge library", { exact: true });
  await expect(list.locator('option[value="rule:W200/fibers"]')).toBeAttached();
  await expect(list.locator('option[value="rule:W200/fibers-2"]')).toBeAttached();
  await expect(list.locator('option[value^="gen:W200/fibers (t 0.2)"]')).toBeAttached();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Still untouched in store (legacy wall_reinforcement preserved).
  const untouched = await page.evaluate(() => {
    const m = window.__osab!.state().model;
    return { hasWr: !!m.area_sections[0].wall_reinforcement, rules: m.hinge_rules?.length ?? 0 };
  });
  expect(untouched).toEqual({ hasWr: true, rules: 0 });

  // 2. Object Properties and Display > Tables show the migrated library entries.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "A1" }], "replace"));
  await expect(page.locator(".props")).toContainText("W200/fibers");

  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Generated Hinges", { exact: true }).check();
  await choose.getByLabel("Hinge Assignments", { exact: true }).check();
  await choose.getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("W200/fibers");
  await expect(page.getByRole("dialog")).toContainText("W200/fibers-2");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // 3. Assign > Area Hinges converts legacy walls first (no refusal) and assigns in one undo step.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "A2" }], "replace"));
  await menu(page, "Assign", "Area Hinges");
  dlg = page.getByRole("dialog", { name: /Area Hinges/ });
  await dlg.getByLabel("Hinge definition / rule 1", { exact: true }).selectOption("W200/fibers");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).not.toBeVisible();

  const converted = await page.evaluate(() => {
    const m = window.__osab!.state().model;
    return {
      hasSecWr: !!m.area_sections[0].wall_reinforcement,
      hasAreaWr: m.areas.some((a: { wall_reinforcement?: unknown }) => !!a.wall_reinforcement),
      rules: (m.hinge_rules ?? []).map((r: { id: string }) => r.id),
      a2Hinges: m.areas.find((a: { id: string }) => a.id === "A2")?.hinges,
    };
  });
  expect(converted).toEqual({
    hasSecWr: false,
    hasAreaWr: false,
    rules: ["W200/fibers", "W200/fibers-2"],
    a2Hinges: [{ property: "W200/fibers" }],
  });

  // 4. Undo goes back to the old wall_reinforcement form.
  await page.evaluate(() => window.__osab!.state().undo());
  const undone = await page.evaluate(() => {
    const m = window.__osab!.state().model;
    return { hasWr: !!m.area_sections[0].wall_reinforcement, rules: m.hinge_rules?.length ?? 0 };
  });
  expect(undone).toEqual({ hasWr: true, rules: 0 });

  // 5. Indonesian labels on old model in Define > Sendi.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Definisi", "Sendi");
  dlg = page.getByRole("dialog", { name: "Sendi" });
  await expect(dlg.getByLabel("Pustaka sendi", { exact: true }).locator('option[value="rule:W200/fibers"]')).toBeAttached();
  await dlg.getByRole("button", { name: "Tutup", exact: true }).click();
});

test("library-form model opened and saved meshes identically via osab mesh", async ({ page }) => {
  const { bin: cli, about } = findOsabCli();

  const orig = {
    version: 5,
    title: "",
    units: { force: "kN", length: "m" },
    stories: [{ id: "S1", z: 3 }],
    materials: [
      { id: "C30", type: "concrete", E: 25e6, nu: 0.2, weight: 24, fc: 30_000 },
      { id: "S500", type: "steel", E: 200e6, nu: 0.3, weight: 78.5, fy: 500_000 },
    ],
    sections: [
      { id: "B300", A: 0.15, I22: 0.001125, I33: 0.003125, J: 0.002, width: 0.3, depth: 0.5 },
    ],
    area_sections: [
      {
        id: "W250",
        type: "shell-thin",
        thickness: 0.25,
        material: "C30",
        property_type: "wall",
        hinges: [{ property: "FW_RULE" }],
      },
      {
        id: "W300",
        type: "shell-thin",
        thickness: 0.3,
        material: "C30",
        property_type: "wall",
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
    hinge_properties: [
      {
        id: "FW_LISTED",
        type: "fiber-wall",
        thickness: 0.3,
        concrete: "C30",
        steel: "S500",
        vertical: 0.004,
      },
      {
        id: "V2_CAP_P1",
        type: "single",
        direction: "V2",
        behaviour: "capacity",
        over: "pier",
        capacity: 600,
      },
      {
        id: "V2_CAP_BEAM",
        type: "single",
        direction: "V2",
        behaviour: "capacity",
        capacity: 250,
      },
    ],
    nodes: [
      { id: "N1", x: 0, y: 0, z: 0 },
      { id: "N2", x: 2, y: 0, z: 0 },
      { id: "N3", x: 0, y: 0, z: 3 },
      { id: "N4", x: 2, y: 0, z: 3 },
      { id: "N5", x: 0, y: 3, z: 0 },
      { id: "N6", x: 2, y: 3, z: 0 },
      { id: "N7", x: 0, y: 3, z: 3 },
      { id: "N8", x: 2, y: 3, z: 3 },
    ],
    supports: [
      { node: "N1", fix: "fixed" },
      { node: "N2", fix: "fixed" },
      { node: "N5", fix: "fixed" },
      { node: "N6", fix: "fixed" },
    ],
    frames: [
      {
        id: "F1",
        type: "frame",
        nodes: ["N3", "N7"],
        section: "B300",
        material: "C30",
        hinges: [{ property: "V2_CAP_BEAM" }],
      },
    ],
    areas: [
      {
        id: "A1",
        nodes: ["N1", "N2", "N4", "N3"],
        section: "W250",
        pier: "P1",
        hinges: [{ property: "V2_CAP_P1" }],
      },
      {
        id: "A2",
        nodes: ["N5", "N6", "N8", "N7"],
        section: "W300",
        pier: "P2",
        hinges: [{ property: "FW_LISTED" }],
      },
    ],
    load_patterns: [],
    load_cases: [],
  };

  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "lib-roundtrip.osab.json"), orig);
  const rt = await page.evaluate(() => ({ ...window.__osab!.state().model, version: 5 }));

  expect(rt.hinge_rules).toHaveLength(1);
  expect(rt.area_sections.find((s: { id: string }) => s.id === "W250")?.hinges).toEqual([{ property: "FW_RULE" }]);
  expect(rt.areas.find((a: { id: string }) => a.id === "A1")?.hinges).toEqual([{ property: "V2_CAP_P1" }]);
  expect(rt.areas.find((a: { id: string }) => a.id === "A2")?.hinges).toEqual([{ property: "FW_LISTED" }]);

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "osab-norm-mesh-"));
  try {
    const fOrig = path.join(dir, "orig.json");
    const fRt = path.join(dir, "rt.json");
    const mOrig = path.join(dir, "mesh-orig.json");
    const mRt = path.join(dir, "mesh-rt.json");
    fs.writeFileSync(fOrig, JSON.stringify(orig, null, 2), "utf8");
    fs.writeFileSync(fRt, JSON.stringify(rt, null, 2), "utf8");
    execFileSync(cli, ["mesh", fOrig, "-o", mOrig], { stdio: "pipe" });
    execFileSync(cli, ["mesh", fRt, "-o", mRt], { stdio: "pipe" });
    const outOrig = fs.readFileSync(mOrig, "utf8");
    const outRt = fs.readFileSync(mRt, "utf8");
    expect(outRt, about).toBe(outOrig);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
