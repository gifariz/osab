// Define > Acceptance (limit states and acceptance checks): define, rename, delete-in-use refusal,
// live acceptance table update without rerun, and Indonesian labels.

import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

async function downloadSavedModel(page: import("@playwright/test").Page) {
  const [download] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Control+s")]);
  return readFileSync((await download.path())!, "utf8");
}

function recordSetModel(extra: Record<string, unknown> = {}) {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    stories: [
      { id: "Base", z: 0 },
      { id: "Story1", z: 3 },
    ],
    materials: [{ id: "S", E: 200_000_000, nu: 0.3, weight: 78.5 }],
    sections: [{ id: "R", A: 0.05, I22: 0.0001, I33: 0.0001, J: 0.0001 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    hinge_properties: [
      {
        id: "H1",
        type: "moment-rotation",
        direction: "M3",
        relative: { moment: false, rotation: false },
        points: [
          [0.0, 20.0],
          [0.02, 25.0],
        ],
        beyond_last: "extrapolate",
        hysteresis: "kinematic",
        limits: { IO: 0.002 },
      },
    ],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R", hinges: [{ at: 0.0, property: "H1" }] }],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: ["uy", "uz", "rx", "rz"] },
    ],
    load_patterns: [{ id: "Dead", type: "dead", self_weight: 1 }],
    load_cases: [{ id: "Dead", type: "linear-static", loads: [{ pattern: "Dead", scale: 1 }] }],
    spectrum_functions: [{ id: "SP", damping: 0.05, points: [[0.0, 1.0], [2.0, 1.0]] }],
    time_functions: [{ id: "TF", points: [[0.0, 0.0], [0.05, 50.0], [0.1, 50.0], [0.15, 0.0]] }],
    ground_motions: [{ id: "GM1", h1: "TF", unit: 1.0, scale: 1.0 }],
    history_cases: [
      { id: "TH1", type: "direct", nonlinear: true, loads: [{ motion: "GM1" }], steps: { count: 15, dt: 0.01 } },
    ],
    load_combinations: [
      { id: "MEAN_SET", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1.0 }] },
    ],
    record_sets: [
      {
        id: "RS1",
        motions: ["GM1"],
        target: { function: "SP", scale: 1.0 },
        periods: [0.2, 2.0],
        mean: "MEAN_SET",
      },
    ],
    ...extra,
  };
}

test("define IO, LS, CP and drift, residual drift, and components checks over a record set mean", async ({ page }) => {
  const base = recordSetModel({ hinge_properties: [], frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }] });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-define.json"), base);

  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await expect(dlg).toBeVisible();

  // Add IO, LS, CP limit states.
  for (const [i, id] of ["IO", "LS", "CP"].entries()) {
    await dlg.getByRole("button", { name: "Add Limit State" }).click();
    await dlg.getByLabel(`Limit state ${i + 1}`, { exact: true }).fill(id);
  }

  // Row 1: Story drift check (limit state disabled and empty).
  await dlg.getByRole("button", { name: "Add Check" }).click();
  await dlg.getByLabel("Check 1 ID", { exact: true }).fill("DRIFT");
  await dlg.getByLabel("Check 1 quantity", { exact: true }).selectOption("story_drift");
  await expect(dlg.getByLabel("Check 1 limit state", { exact: true })).toBeDisabled();
  await expect(dlg.getByLabel("Check 1 limit state", { exact: true })).toHaveValue("");
  await dlg.getByLabel("Check 1 limit", { exact: true }).fill("0.02");
  await dlg.getByLabel("Check 1 over", { exact: true }).selectOption("MEAN_SET");
  await dlg.getByLabel("Check 1 statistic", { exact: true }).selectOption("mean");

  // Row 2: Residual story drift check (at: "end").
  await dlg.getByRole("button", { name: "Add Check" }).click();
  await dlg.getByLabel("Check 2 ID", { exact: true }).fill("RESID");
  await dlg.getByLabel("Check 2 quantity", { exact: true }).selectOption("story_drift");
  await dlg.getByLabel("Check 2 limit", { exact: true }).fill("0.01");
  await dlg.getByLabel("Check 2 at the end (residual)", { exact: true }).check();
  await dlg.getByLabel("Check 2 over", { exact: true }).selectOption("MEAN_SET");
  await dlg.getByLabel("Check 2 statistic", { exact: true }).selectOption("max");

  // Row 3: Components check (limit and at-end disabled and empty).
  await dlg.getByRole("button", { name: "Add Check" }).click();
  await dlg.getByLabel("Check 3 ID", { exact: true }).fill("COMP_LS");
  await dlg.getByLabel("Check 3 quantity", { exact: true }).selectOption("components");
  await expect(dlg.getByLabel("Check 3 limit", { exact: true })).toBeDisabled();
  await expect(dlg.getByLabel("Check 3 limit", { exact: true })).toHaveValue("");
  await expect(dlg.getByLabel("Check 3 at the end (residual)", { exact: true })).toBeDisabled();
  await dlg.getByLabel("Check 3 limit state", { exact: true }).selectOption("LS");
  await dlg.getByLabel("Check 3 over", { exact: true }).selectOption("MEAN_SET");
  await dlg.getByLabel("Check 3 statistic", { exact: true }).selectOption("mean");

  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg.getByRole("alert")).toHaveCount(0);
  await dlg.getByRole("button", { name: "Cancel", exact: true }).click();

  const saved = JSON.parse(await downloadSavedModel(page));
  expect(saved.limit_states).toEqual([{ id: "IO" }, { id: "LS" }, { id: "CP" }]);
  expect(saved.acceptance).toEqual({
    checks: [
      { id: "DRIFT", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean" },
      { id: "RESID", quantity: "story_drift", limit: 0.01, at: "end", over: "MEAN_SET", statistic: "max" },
      { id: "COMP_LS", quantity: "components", limit_state: "LS", over: "MEAN_SET", statistic: "mean" },
    ],
  });
});

test("clearing and retyping a used limit state id still follows into checks and hinge limits", async ({ page }) => {
  const model = recordSetModel({
    limit_states: [{ id: "IO" }, { id: "LS" }],
    acceptance: {
      checks: [{ id: "C_IO", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "mean" }],
    },
  });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-clear-retype.json"), model);

  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  const input = dlg.getByLabel("Limit state 1", { exact: true });
  await input.fill("");
  await input.fill("IO_RETYPED");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);

  const saved = JSON.parse(await downloadSavedModel(page));
  expect(saved.limit_states).toEqual([{ id: "IO_RETYPED" }, { id: "LS" }]);
  expect(saved.hinge_properties?.[0]?.limits).toEqual({ IO_RETYPED: 0.002 });
  expect(saved.acceptance?.checks?.[0]?.limit_state).toBe("IO_RETYPED");
});

test("no-change Apply keeps key order, long limit precision, and leaves model clean with no undo entry", async ({ page }) => {
  const longLimit = 0.0123456789012345;
  const model = recordSetModel({
    limit_states: [{ id: "IO" }],
    acceptance: {
      checks: [
        { id: "RESID", quantity: "story_drift", limit: longLimit, at: "end", over: "MEAN_SET", statistic: "mean", note: "kept" },
      ],
    },
  });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-noop.json"), model);
  const beforeText = await downloadSavedModel(page);

  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);

  const state = await page.evaluate(() => ({
    dirty: window.__osab!.state().dirty,
    pastLen: window.__osab!.state().past.length,
  }));
  expect(state.dirty).toBe(false);
  expect(state.pastLen).toBe(0);

  const afterText = await downloadSavedModel(page);
  expect(afterText).toBe(beforeText);
});

test("renaming a limit state follows into hinge property limits and acceptance checks", async ({ page }) => {
  const model = recordSetModel({
    limit_states: [{ id: "IO" }, { id: "LS" }],
    acceptance: {
      checks: [{ id: "C_IO", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "mean" }],
    },
  });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-rename.json"), model);

  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await dlg.getByLabel("Limit state 1", { exact: true }).fill("IO_RENAMED");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg.getByRole("alert")).toHaveCount(0);

  const after = await page.evaluate(() => {
    const m = window.__osab!.state().model;
    return {
      limit_states: m.limit_states,
      hingeLimits: m.hinge_properties?.[0]?.limits,
      checkLs: m.acceptance?.checks?.[0]?.limit_state,
    };
  });
  expect(after.limit_states).toEqual([{ id: "IO_RENAMED" }, { id: "LS" }]);
  expect(after.hingeLimits).toEqual({ IO_RENAMED: 0.002 });
  expect(after.checkLs).toBe("IO_RENAMED");
});

test("deleting a limit state in use is refused naming the users", async ({ page }) => {
  const model = recordSetModel({
    limit_states: [{ id: "IO" }, { id: "LS" }],
    acceptance: {
      checks: [{ id: "C_IO", quantity: "components", limit_state: "IO", over: "MEAN_SET", statistic: "mean" }],
    },
  });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-delete-refuse.json"), model);
  const before = await page.evaluate(() => JSON.stringify(window.__osab!.state().model));

  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await dlg.getByRole("button", { name: "Delete limit state IO", exact: true }).click();
  await expect(dlg.getByRole("alert")).toContainText("H1");
  await expect(dlg.getByRole("alert")).toContainText("C_IO");
  await expect(dlg.getByLabel("Limit state 1", { exact: true })).toHaveValue("IO");
  await dlg.getByRole("button", { name: "Cancel", exact: true }).click();

  const after = await page.evaluate(() => JSON.stringify(window.__osab!.state().model));
  expect(after).toBe(before);
});

test("editing a drift check limit after a run updates acceptance ratios with no rerun", async ({ page }) => {
  const model = recordSetModel({
    limit_states: [{ id: "IO" }],
    acceptance: {
      checks: [{ id: "DRIFT", quantity: "story_drift", limit: 0.02, over: "MEAN_SET", statistic: "mean" }],
    },
  });
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "acc-live.json"), model);
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="TH1"]').first()).toBeAttached({ timeout: 60_000 });

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByTestId("table-acceptance-checks").locator("tbody tr").first()).toBeVisible();
  const r0 = await page.evaluate(() => window.__osab!.state().acceptance?.checks[0]?.largest_ratio ?? null);
  expect(r0).not.toBeNull();
  expect(r0!).toBeGreaterThan(0);
  await page.getByRole("dialog", { name: "Tables", exact: true }).getByRole("button", { name: "Close", exact: true }).click();

  // Halve the drift limit in Define > Acceptance: results must stay (no rerun).
  const runBefore = await page.evaluate(() => window.__osab!.state().resultsRun);
  await menu(page, "Define", "Acceptance");
  const dlg = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await dlg.getByLabel("Check 1 limit", { exact: true }).fill("0.01");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();

  const afterEdit = await page.evaluate(() => ({
    hasResults: window.__osab!.state().results !== null,
    resultsRun: window.__osab!.state().resultsRun,
  }));
  expect(afterEdit.hasResults).toBe(true);
  expect(afterEdit.resultsRun).toBe(runBefore);

  // Reopen Acceptance Ratios: ratio must double with no rerun.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByTestId("table-acceptance-checks").locator("tbody tr").first()).toBeVisible();
  const r1 = await page.evaluate(() => window.__osab!.state().acceptance?.checks[0]?.largest_ratio ?? null);
  expect(r1).not.toBeNull();
  expect(Math.abs(r1! - 2 * r0!)).toBeLessThanOrEqual(1e-9 * Math.abs(r1!));
  await page.getByRole("dialog", { name: "Tables", exact: true }).getByRole("button", { name: "Close", exact: true }).click();

  // Adding a residual drift check after a run without an end snapshot shows the engine's message.
  await menu(page, "Define", "Acceptance");
  const dlg2 = page.getByRole("dialog", { name: "Acceptance", exact: true });
  await dlg2.getByRole("button", { name: "Add Check" }).click();
  await dlg2.getByLabel("Check 2 ID", { exact: true }).fill("RESID");
  await dlg2.getByLabel("Check 2 limit", { exact: true }).fill("0.01");
  await dlg2.getByLabel("Check 2 at the end (residual)", { exact: true }).check();
  await dlg2.getByRole("button", { name: "OK", exact: true }).click();

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByTestId("table-acceptance-checks")).toContainText("no snapshot at the record's end; run the case again");
});

test("Indonesian labels in Define > Acceptance", async ({ page }) => {
  await openApp(page);
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Definisi", "Penerimaan");
  const dlg = page.getByRole("dialog", { name: "Penerimaan", exact: true });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByRole("heading", { name: "Keadaan batas" })).toBeVisible();
  await expect(dlg.getByRole("heading", { name: "Pemeriksaan penerimaan" })).toBeVisible();
  await expect(dlg.getByRole("button", { name: "Tambah Keadaan Batas" })).toBeVisible();
  await expect(dlg.getByRole("button", { name: "Tambah Pemeriksaan" })).toBeVisible();
});
