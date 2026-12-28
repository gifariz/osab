// Click tests for W5 piece 2: nonlinear material curves and fiber walls.

import { expect, test } from "@playwright/test";

import { withFileFormat } from "../src/model/io/normalize";
import { manderPoints, bilinearPoints } from "../src/model/materialCurves";
import { menu, openApp } from "./helpers";

function expectPtsClose(actual: [number, number][], expected: [number, number][], relTol = 1e-6) {
  expect(actual).toHaveLength(expected.length);
  for (let i = 0; i < expected.length; i++) {
    for (let j = 0; j < 2; j++) {
      const a = actual[i][j];
      const b = expected[i][j];
      if (b === 0) expect(Math.abs(a)).toBeLessThanOrEqual(1e-9);
      else expect(Math.abs(a - b) / Math.abs(b)).toBeLessThanOrEqual(relTol);
    }
  }
}

test("Mander on Concrete saves C30 points and from metadata", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Concrete");
  await dlg.getByLabel("Modulus of elasticity E", { exact: true }).fill("30000");
  await dlg.getByLabel("f'c", { exact: true }).fill("30");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("mander");
  await expect(dlg.getByLabel("Strain at f'c", { exact: true })).toHaveValue("0.002");
  await expect(dlg.getByLabel("Ultimate strain", { exact: true })).toHaveValue("0.006");
  await expect(dlg.getByLabel("Falling slope", { exact: true })).toHaveValue("-0.1");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const mat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Concrete"));
  expect(mat?.nonlinear?.from).toEqual({ curve: "mander", fc: 30_000, strain_at_fc: 0.002, strain_at_ultimate: 0.006, final_slope: -0.1 });
  expect(mat?.nonlinear?.hysteresis).toBe("concrete");
  expectPtsClose(mat!.nonlinear!.points, manderPoints(30_000, 0.002, 30e6, 0.006, -0.1), 1e-9);
});

test("Mander refuses E <= f'c / strain at f'c, keeps preview empty, and leaves saved JSON unchanged", async ({ page }) => {
  await openApp(page);
  const beforeJson = JSON.stringify(withFileFormat(await page.evaluate(() => window.__osab!.state().model)));
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Concrete");
  await dlg.getByLabel("f'c", { exact: true }).fill("30");
  // f'c / 0.002 = 15000 MPa; enter E = 14000 MPa (below the secant modulus).
  await dlg.getByLabel("Modulus of elasticity E", { exact: true }).fill("14000");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("mander");
  // Preview table has no rows while E <= f'c / eps0.
  await expect(dlg.locator("table.data tbody tr")).toHaveCount(0);
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg).toContainText("For the Mander curve, E must be above f'c / strain at f'c.");
  const afterJson = JSON.stringify(withFileFormat(await page.evaluate(() => window.__osab!.state().model)));
  expect(afterJson).toBe(beforeJson);
});

test("bilinear on Steel saves R400 points and from metadata", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await dlg.getByLabel("Modulus of elasticity E", { exact: true }).fill("200000");
  await dlg.getByLabel("Fy", { exact: true }).fill("400");
  await dlg.getByLabel("Fu", { exact: true }).fill("520");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("bilinear");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const mat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Steel"));
  expect(mat?.nonlinear?.from).toEqual({ curve: "bilinear", fy: 400_000, fu: 520_000 });
  expect(mat?.nonlinear?.hysteresis).toBe("kinematic");
  expectPtsClose(mat!.nonlinear!.points, bilinearPoints(400_000, 520_000, 200e6), 1e-9);
});

test("User points validates each error and saves valid points", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Name", { exact: true }).fill("Custom");
  await dlg.getByLabel("Material type").selectOption("other");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("user");

  // Non-number error
  await dlg.getByLabel("Strain 1", { exact: true }).fill("abc");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("strictly increasing strains");

  // Non-increasing strains error
  await dlg.getByLabel("Strain 1", { exact: true }).fill("0");
  await dlg.getByLabel("Stress 1", { exact: true }).fill("-100");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("strictly increasing strains");

  // Missing (0, 0)
  await dlg.getByLabel("Strain 1", { exact: true }).fill("-0.002");
  await dlg.getByLabel("Strain 2", { exact: true }).fill("0.001");
  await dlg.getByLabel("Stress 2", { exact: true }).fill("50");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("(0, 0)");

  // Wrong stress sign
  await dlg.getByLabel("Strain 2", { exact: true }).fill("0");
  await dlg.getByLabel("Stress 2", { exact: true }).fill("0");
  await dlg.getByLabel("Stress 1", { exact: true }).fill("100");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("strain's sign");

  // Valid points + Add row / Delete row
  await dlg.getByLabel("Stress 1", { exact: true }).fill("-100");
  await dlg.getByRole("button", { name: "Add row", exact: true }).click();
  await dlg.getByLabel("Strain 4", { exact: true }).fill("0.01");
  await dlg.getByLabel("Stress 4", { exact: true }).fill("120");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  const mat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Custom"));
  expect(mat?.nonlinear?.from).toBeUndefined();
  expect(mat?.nonlinear?.points).toEqual([
    [-0.002, -100_000],
    [0, 0],
    [0.002, 100_000],
    [0.01, 120_000],
  ]);

  // Delete row works
  await dlg.getByLabel("Strain 4", { exact: true }).focus();
  await dlg.getByRole("button", { name: "Delete row", exact: true }).click();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const mat2 = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Custom"));
  expect(mat2?.nonlinear?.points).toHaveLength(3);
});

test("Edit as user points copies generated points and drops from", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("bilinear");
  await dlg.getByRole("button", { name: "Edit as user points", exact: true }).click();
  await expect(dlg.getByLabel("Curve", { exact: true })).toHaveValue("user");
  await expect(dlg.getByLabel("Strain 1", { exact: true })).toBeEnabled();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const mat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Steel"));
  expect(mat?.nonlinear?.from).toBeUndefined();
  expect(mat?.nonlinear?.points).toHaveLength(5);
});

test("hysteresis options follow material type", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });

  await dlg.getByLabel("Materials", { exact: true }).selectOption("Concrete");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  const hys = dlg.getByLabel("Hysteresis", { exact: true });
  await expect(hys).toBeDisabled();
  await expect(hys).toHaveValue("concrete");

  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(hys).toBeEnabled();
  await expect(hys).toHaveValue("kinematic");
  const opts = await hys.locator("option").allTextContents();
  expect(opts).toEqual(["Kinematic", "Takeda", "Isotropic", "Pivot"]);
});

test("energy factor is shown for Concrete and hidden for Steel", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });

  await dlg.getByLabel("Materials", { exact: true }).selectOption("Concrete");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  const ef = dlg.getByLabel("Energy factor", { exact: true });
  await expect(ef).toBeVisible();
  await expect(ef).toHaveValue("0");
  await ef.fill("1.5");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("0 to 1");
  await ef.fill("0.5");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const cMat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Concrete"));
  expect(cMat?.nonlinear?.energy_factor).toBe(0.5);

  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByLabel("Energy factor", { exact: true })).toHaveCount(0);
});

test("pivot fields show alpha1, alpha2, beta1, beta2, read-only eta = 0 and hint", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await dlg.getByLabel("Hysteresis", { exact: true }).selectOption("pivot");

  await expect(dlg.getByLabel("α1", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("α2", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("β1", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("β2", { exact: true })).toBeVisible();
  const eta = dlg.getByLabel("η", { exact: true });
  await expect(eta).toBeDisabled();
  await expect(eta).toHaveValue("0");
  await expect(dlg.getByText("η is fixed at 0.")).toBeVisible();

  await dlg.getByLabel("α1", { exact: true }).fill("0");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("greater than 0");

  await dlg.getByLabel("α1", { exact: true }).fill("8");
  await dlg.getByLabel("α2", { exact: true }).fill("9");
  await dlg.getByLabel("β1", { exact: true }).fill("0.6");
  await dlg.getByLabel("β2", { exact: true }).fill("0.7");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const mat = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Steel"));
  expect(mat?.nonlinear?.pivot).toEqual({ alpha1: 8, alpha2: 9, beta1: 0.6, beta2: 0.7, eta: 0 });
});

test("limits table with and without limit_states", async ({ page }) => {
  await openApp(page);
  // Without limit_states: table greyed, hint shown, existing limits kept untouched.
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    const raw = {
      ...m,
      materials: m.materials.map((x) =>
        x.id === "Steel"
          ? {
              ...x,
              nonlinear: {
                points: [
                  [-0.002, -345_000],
                  [0, 0],
                  [0.002, 345_000],
                ],
                hysteresis: "kinematic",
                limits: { IO: { compression: -0.005, tension: 0.01 } },
              },
            }
          : x,
      ),
    };
    window.__osab!.open(raw, "no-ls.osab.json");
  });
  await menu(page, "Define", "Materials");
  let dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await expect(dlg.getByText("No limit states defined in the model.")).toBeVisible();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const kept = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Steel")?.nonlinear?.limits);
  expect(kept).toEqual({ IO: { compression: -0.005, tension: 0.01 } });
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // With limit_states: editable rows, sign validation, and save.
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    window.__osab!.open({ ...m, limit_states: [{ id: "IO" }, { id: "LS" }] }, "with-ls.osab.json");
  });
  await menu(page, "Define", "Materials");
  dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Steel");
  await expect(dlg.getByLabel("IO Compression", { exact: true })).toHaveValue("-0.005");
  await expect(dlg.getByLabel("IO Tension", { exact: true })).toHaveValue("0.01");

  // Sign error: positive compression
  await dlg.getByLabel("LS Compression", { exact: true }).fill("0.01");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("compression must be negative");

  await dlg.getByLabel("LS Compression", { exact: true }).fill("-0.02");
  await dlg.getByLabel("LS Tension", { exact: true }).fill("0.05");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const saved = await page.evaluate(() => window.__osab!.state().model.materials.find((m) => m.id === "Steel")?.nonlinear?.limits);
  expect(saved).toEqual({
    IO: { compression: -0.005, tension: 0.01 },
    LS: { compression: -0.02, tension: 0.05 },
  });
});

test("unticking nonlinear curve is blocked while a wall uses the material", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    ([c30Pts, r400Pts]) => {
      const m = window.__osab!.state().model;
      const raw = {
        ...m,
        materials: m.materials.map((x) =>
          x.id === "Concrete"
            ? { ...x, fc: 30_000, nonlinear: { points: c30Pts, hysteresis: "concrete" } }
            : x.id === "Steel"
              ? { ...x, fy: 400_000, fu: 520_000, nonlinear: { points: r400Pts, hysteresis: "kinematic" } }
              : x,
        ),
        area_sections: [
          ...m.area_sections,
          {
            id: "W300",
            type: "shell-thin",
            property_type: "wall",
            material: "Concrete",
            thickness: 0.3,
            wall_reinforcement: { vertical: 0.005, concrete: "Concrete", steel: "Steel", fibers: { concrete: 7, steel: 6 }, bars_out_of_concrete: true },
          },
        ],
      };
      window.__osab!.open(raw, "wall-used.osab.json");
    },
    [manderPoints(30_000), bilinearPoints(400_000, 520_000)] as const,
  );
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("Concrete");
  const cb = dlg.getByLabel("Nonlinear curve (used by nonlinear cases)");
  await expect(cb).toBeChecked();
  await expect(cb).toBeDisabled();
  await expect(dlg.getByText("Used by the fiber wall of W300.")).toBeVisible();
});

test("fiber wall group shows only for Wall, filters materials, defaults 7/6, validates ratio", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    ([c30Pts, r400Pts]) => {
      const m = window.__osab!.state().model;
      const raw = {
        ...m,
        materials: [
          { id: "C30", type: "concrete", E: 30e6, nu: 0.2, fc: 30_000, nonlinear: { points: c30Pts, hysteresis: "concrete" } },
          { id: "R400", type: "steel", E: 200e6, nu: 0.3, fy: 400_000, fu: 520_000, nonlinear: { points: r400Pts, hysteresis: "kinematic" } },
          { id: "PlainC", type: "concrete", E: 27e6, nu: 0.2, fc: 28_000 },
        ],
      };
      window.__osab!.open(raw, "fiber-wall.osab.json");
    },
    [manderPoints(30_000), bilinearPoints(400_000, 520_000)] as const,
  );

  await menu(page, "Define", "Area Sections");
  const dlg = page.getByRole("dialog", { name: "Area Sections" });
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Name", { exact: true }).fill("W250");

  // Hidden for Slab and Deck
  await dlg.getByLabel("Property type").selectOption("slab");
  await expect(dlg.getByLabel("Fiber wall (nonlinear vertical reinforcement)")).toHaveCount(0);
  await dlg.getByLabel("Property type").selectOption("deck");
  await expect(dlg.getByLabel("Fiber wall (nonlinear vertical reinforcement)")).toHaveCount(0);

  // Shown for Wall
  await dlg.getByLabel("Property type").selectOption("wall");
  await dlg.getByLabel("Fiber wall (nonlinear vertical reinforcement)").check();

  // Material lists filtered
  expect(await dlg.getByLabel("Concrete material", { exact: true }).locator("option").allTextContents()).toEqual(["C30"]);
  expect(await dlg.getByLabel("Steel material", { exact: true }).locator("option").allTextContents()).toEqual(["R400"]);

  // 7/6 defaults and bars_out_of_concrete on
  await expect(dlg.getByLabel("Concrete fibers", { exact: true })).toHaveValue("7");
  await expect(dlg.getByLabel("Steel fibers", { exact: true })).toHaveValue("6");
  await expect(dlg.getByLabel("Subtract bar area from concrete")).toBeChecked();

  // Ratio range error
  await dlg.getByLabel("Vertical reinforcement ratio", { exact: true }).fill("1.2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.locator(".error")).toContainText("above 0, below 1");

  // Valid ratio shows percentage and saves
  await dlg.getByLabel("Vertical reinforcement ratio", { exact: true }).fill("0.005");
  await expect(dlg.getByText("= 0.5 %")).toBeVisible();
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  const sec = await page.evaluate(() => window.__osab!.state().model.area_sections.find((s) => s.id === "W250"));
  expect(sec?.wall_reinforcement).toEqual({
    vertical: 0.005,
    concrete: "C30",
    steel: "R400",
    fibers: { concrete: 7, steel: 6 },
    bars_out_of_concrete: true,
  });
});

test("Apply keeps nonlinear, wall_reinforcement, and an area's override", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    ([c30Pts, r400Pts]) => {
      const m = window.__osab!.state().model;
      const raw = {
        ...m,
        materials: [
          { id: "C30", type: "concrete", E: 30e6, nu: 0.2, fc: 30_000, nonlinear: { points: c30Pts, hysteresis: "concrete", energy_factor: 0.4 } },
          { id: "R400", type: "steel", E: 200e6, nu: 0.3, fy: 400_000, fu: 520_000, nonlinear: { points: r400Pts, hysteresis: "kinematic" } },
        ],
        area_sections: [
          {
            id: "W300",
            type: "shell-thin",
            property_type: "wall",
            material: "C30",
            thickness: 0.3,
            wall_reinforcement: { vertical: 0.005, concrete: "C30", steel: "R400", fibers: { concrete: 7, steel: 6 }, bars_out_of_concrete: true },
          },
        ],
        nodes: [
          { id: "1", x: 0, y: 0, z: 0 },
          { id: "2", x: 4, y: 0, z: 0 },
          { id: "3", x: 4, y: 0, z: 3 },
          { id: "4", x: 0, y: 0, z: 3 },
        ],
        areas: [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "W300", wall_reinforcement: { vertical: 0.01 } }],
      };
      window.__osab!.open(raw, "keep.osab.json");
    },
    [manderPoints(30_000), bilinearPoints(400_000, 520_000)] as const,
  );

  await menu(page, "Define", "Materials");
  const mDlg = page.getByRole("dialog", { name: "Materials" });
  await mDlg.getByLabel("Materials", { exact: true }).selectOption("C30");
  await mDlg.getByLabel("Modulus of elasticity E", { exact: true }).fill("31000");
  await mDlg.getByRole("button", { name: "Apply", exact: true }).click();
  await mDlg.getByRole("button", { name: "Close", exact: true }).click();

  await menu(page, "Define", "Area Sections");
  const aDlg = page.getByRole("dialog", { name: "Area Sections" });
  await aDlg.getByLabel("Area Sections", { exact: true }).selectOption("W300");
  await aDlg.getByLabel("Thickness", { exact: true }).fill("350");
  await aDlg.getByRole("button", { name: "Apply", exact: true }).click();
  await aDlg.getByRole("button", { name: "Close", exact: true }).click();

  const state = await page.evaluate(() => window.__osab!.state().model);
  expect(state.materials.find((m) => m.id === "C30")?.nonlinear?.energy_factor).toBe(0.4);
  expect(state.area_sections.find((s) => s.id === "W300")?.wall_reinforcement?.vertical).toBe(0.005);
  expect(state.areas.find((a) => a.id === "A1")?.wall_reinforcement?.vertical).toBe(0.01);
});

test("model in N-mm shows stress in MPa and saves in the model's units", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => {
    const raw = {
      version: 5,
      units: { force: "N", length: "mm" },
      dimension: "3D",
      materials: [{ id: "C30", type: "concrete", E: 30000, nu: 0.2, fc: 30 }],
      sections: [],
      area_sections: [],
      nodes: [],
      frames: [],
      areas: [],
      supports: [],
      load_patterns: [{ id: "Dead", self_weight: 1 }],
      load_cases: [{ id: "Dead", type: "linear-static", loads: [{ pattern: "Dead", scale: 1 }] }],
    };
    window.__osab!.open(raw, "nmm.osab.json");
  });

  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog", { name: "Materials" });
  await dlg.getByLabel("Materials", { exact: true }).selectOption("C30");
  await expect(dlg.getByLabel("f'c", { exact: true })).toHaveValue("30");
  await dlg.getByLabel("Nonlinear curve (used by nonlinear cases)").check();
  await expect(dlg.getByText("Stress (MPa)")).toBeVisible();
  await expect(dlg.getByLabel("Stress 2", { exact: true })).toHaveValue("-30");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  const savedModel = await page.evaluate(() => window.__osab!.state().model);
  const written = withFileFormat(savedModel);
  // Opened from N-mm, converted to the app's model units (kN, m) on open; stress is kN/m² (= kPa).
  expect(written.version).toBe(5);
  expect(written.units).toEqual({ force: "kN", length: "m" });
  const c30 = written.materials.find((m) => m.id === "C30");
  expect(c30?.nonlinear?.from?.fc).toBeCloseTo(30_000, 6);
  expect(c30?.nonlinear?.points[1][1]).toBeCloseTo(-30_000, 6);
});

test("Indonesian labels show after a language switch", async ({ page }) => {
  await openApp(page);
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Definisi", "Material");
  const mDlg = page.getByRole("dialog", { name: "Material" });
  await expect(mDlg.getByLabel("Kurva nonlinier (dipakai kasus nonlinier)")).toBeVisible();
  await mDlg.getByLabel("Kurva nonlinier (dipakai kasus nonlinier)").check();
  await expect(mDlg.getByLabel("Kurva", { exact: true })).toBeVisible();
  await expect(mDlg.getByLabel("Histeresis", { exact: true })).toBeVisible();
  await mDlg.getByRole("button", { name: "Tutup", exact: true }).click();

  await menu(page, "Definisi", "Penampang Area");
  const aDlg = page.getByRole("dialog", { name: "Penampang Area" });
  await aDlg.getByRole("button", { name: "Tambah Baru…" }).click();
  await aDlg.getByLabel("Tipe properti").selectOption("wall");
  await expect(aDlg.getByLabel("Dinding serat (tulangan vertikal nonlinier)")).toBeVisible();
});
