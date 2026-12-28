// S5 envelope selection: direct history form defaults to all kinds (written as missing),
// selecting two kinds runs and shows kept tables while saying omitted kinds were not kept,
// and Indonesian labels work in both the form and the tables dialog.

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

const CANTILEVER_MODEL = {
  version: 5,
  title: "S5 envelope selection test",
  dimension: "3D",
  units: { force: "kN", length: "m" },
  stories: [{ id: "BASE", z: 0.0 }, { id: "S1", z: 3.0 }],
  materials: [{ id: "STEEL", E: 200e6, nu: 0.3, weight: 78.5 }],
  sections: [{ id: "COL", A: 0.05, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
  hinge_properties: [
    {
      id: "H_M3",
      type: "moment-rotation",
      direction: "M3",
      relative: { moment: false, rotation: false },
      points: [[0.0, 20.0], [0.02, 25.0]],
      beyond_last: "extrapolate",
      hysteresis: "kinematic",
    },
  ],
  nodes: [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 0, y: 0, z: 3 },
  ],
  supports: [
    { node: "1", fix: "fixed" },
    { node: "2", fix: ["uy", "uz", "rx", "rz"] },
  ],
  frames: [
    { id: "C1", type: "frame", nodes: ["1", "2"], material: "STEEL", section: "COL", hinges: [{ at: 0.1, property: "H_M3" }] },
  ],
  areas: [],
  area_sections: [],
  springs: [],
  links: [],
  load_patterns: [{ id: "DEAD", type: "dead", self_weight: 1 }],
  load_cases: [{ id: "DEAD", type: "linear-static", loads: [{ pattern: "DEAD", scale: 1 }] }],
  combinations: [],
  time_functions: [
    { id: "PULSE", dt: 0.01, values: [0, 5, 10, 15, 20, 10, 0, -10, -20, -15, -10, -5, 0, 0, 0, 0] },
  ],
  ground_motions: [{ id: "GM1", h1: "PULSE", unit: 1, scale: 1 }],
  history_cases: [],
};

async function openNewDirectForm(page: Page) {
  await menu(page, "Define", "Load Cases");
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("direct");
  return dlg;
}

test("select two envelope kinds on a nonlinear direct history, run, tables show kept kinds and say others were not kept, plus Indonesian labels", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "s5-envelopes.json"), CANTILEVER_MODEL);

  const dlg = await openNewDirectForm(page);
  await dlg.getByLabel("Name", { exact: true }).fill("NLTH_S5");
  await dlg.getByRole("checkbox", { name: "Nonlinear (laws with memory, hinges, fibers)", exact: true }).check();
  await dlg.getByRole("button", { name: "The records' step and length" }).click();

  // All 6 envelope kinds are checked by default.
  for (const label of ["Primary", "Frames", "Shells", "Stories", "Piers", "Components"]) {
    await expect(dlg.getByRole("checkbox", { name: label, exact: true })).toBeChecked();
  }

  // Uncheck Frames, Shells, Piers, Components — keeping Primary and Stories only.
  for (const label of ["Frames", "Shells", "Piers", "Components"]) {
    await dlg.getByRole("checkbox", { name: label, exact: true }).uncheck();
  }
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  const savedCase = await page.evaluate(() => window.__osab!.state().model.history_cases?.[0]);
  expect(savedCase?.id).toBe("NLTH_S5");
  expect(savedCase?.output?.envelopes).toEqual(["primary", "stories"]);

  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Run analysis (F5).
  await page.keyboard.press("F5");
  await expect.poll(() => page.evaluate(() => Boolean(window.__osab!.state().results)), { timeout: 60_000 }).toBe(true);

  // Open Display > Tables and pick two kept tables (Joint Displacements, Story Drifts)
  // and two omitted tables (Frame Forces, Component States).
  await menu(page, "Display", "Tables");
  const tbl = page.getByRole("dialog");
  await tbl.getByLabel("Joint Displacements", { exact: true }).check();
  await tbl.getByLabel("Story Drifts", { exact: true }).check();
  await tbl.getByLabel("Frame Forces", { exact: true }).check();
  await tbl.getByLabel("Component States", { exact: true }).check();
  await tbl.getByRole("button", { name: "OK", exact: true }).click();

  // Kept: Joint Displacements shows NLTH_S5 rows and no omitted-envelope notice.
  await tbl.getByRole("button", { name: "Joint Displacements", exact: true }).click();
  await expect(tbl.locator("tbody tr").first()).toBeVisible();
  await expect(tbl.locator("tbody")).toContainText("NLTH_S5");
  await expect(tbl.getByTestId("table-envelopes-omitted")).toHaveCount(0);

  // Kept: Story Drifts shows NLTH_S5 rows and no omitted-envelope notice.
  await tbl.getByRole("button", { name: "Story Drifts", exact: true }).click();
  await expect(tbl.locator("tbody tr").first()).toBeVisible();
  await expect(tbl.locator("tbody")).toContainText("NLTH_S5");
  await expect(tbl.getByTestId("table-envelopes-omitted")).toHaveCount(0);

  // Omitted: Frame Forces says Frames envelopes were not kept for NLTH_S5.
  await tbl.getByRole("button", { name: "Frame Forces", exact: true }).click();
  await expect(tbl.getByTestId("table-envelopes-omitted")).toContainText("Frames envelopes were not kept for:");
  await expect(tbl.getByTestId("table-envelopes-omitted")).toContainText("NLTH_S5");

  // Omitted: Component States says Components envelopes were not kept for NLTH_S5.
  await tbl.getByRole("button", { name: "Component States", exact: true }).click();
  await expect(tbl.getByTestId("table-envelopes-omitted")).toContainText("Components envelopes were not kept for:");
  await expect(tbl.getByTestId("table-envelopes-omitted")).toContainText("NLTH_S5");

  await tbl.getByRole("button", { name: "Close", exact: true }).click();

  // Switch to Indonesian via Options > Preferences and verify labels in Tables and the Direct History form.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Tampilkan", "Tabel");
  const tblId = page.getByRole("dialog");
  await tblId.getByLabel("Gaya Frame", { exact: true }).check();
  await tblId.getByLabel("Keadaan Komponen", { exact: true }).check();
  await tblId.getByRole("button", { name: "OK", exact: true }).click();
  await tblId.getByRole("button", { name: "Gaya Frame", exact: true }).click();
  await expect(tblId.getByTestId("table-envelopes-omitted")).toContainText("Selubung Rangka tidak disimpan untuk:");
  await tblId.getByRole("button", { name: "Keadaan Komponen", exact: true }).click();
  await expect(tblId.getByTestId("table-envelopes-omitted")).toContainText("Selubung Komponen tidak disimpan untuk:");
  await tblId.getByRole("button", { name: "Tutup", exact: true }).click();

  await menu(page, "Definisi", "Kasus Beban");
  const dlgId = page.getByRole("dialog");
  await dlgId.getByText("NLTH_S5", { exact: true }).click();
  await expect(dlgId.getByText("Simpan selubung dari", { exact: true })).toBeVisible();
  await expect(dlgId.getByRole("checkbox", { name: "Utama", exact: true })).toBeChecked();
  await expect(dlgId.getByRole("checkbox", { name: "Lantai", exact: true })).toBeChecked();
  await expect(dlgId.getByRole("checkbox", { name: "Rangka", exact: true })).not.toBeChecked();
  await expect(dlgId.getByRole("checkbox", { name: "Komponen", exact: true })).not.toBeChecked();
  await dlgId.getByRole("button", { name: "Tutup", exact: true }).click();
});
