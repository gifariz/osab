// PIECE 4 e2e:
// 1. Import dialog shows converter Report.warnings first (before Unknown / Not converted), in en and id.
// 2. New nonlinear static case in a model with fiber walls starts with events = "off" and shows the hint,
//    while an existing nonlinear static case keeps its own events setting unchanged.

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

function portalWithWarnings(): Buffer {
  const e2k = `$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "C"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.5 B 0.5
$ FRAME HINGE PROPERTIES
  HINGE "H1"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  HYSTYPE "Kinematic"
  HINGE "H1"  "-E"  -0.02 -20
  HINGE "H1"  "-D"  -0.015 -20
  HINGE "H1"  "-C"  -0.01 -110
  HINGE "H1"  "-B"  0 -100
  HINGE "H1"  "B"  0 100
  HINGE "H1"  "C"  0.01 110
  HINGE "H1"  "D"  0.015 20
  HINGE "H1"  "E"  0.02 20
  HINGE "H1"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
$ POINT COORDINATES
  POINT "1"  0 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
$ ANALYSIS OPTIONS
  MODELHINGESINLINKS "Yes"  HINGEDAMPINGOPTION "KT"
$ ANALYSIS MODEL INFORMATION
  ANALYSISMODELINFO  "Default"    STRUCTUREOPTION "All"    EXCLUDEHINGES "Yes"    ISACTIVEANALYSISMODEL "Yes"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H1"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ END OF MODEL FILE
`;
  return Buffer.from(e2k, "utf8");
}

async function importFile(page: Page, name: string, buffer: Buffer, menuTop = "File", menuItem = "Import…") {
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), menu(page, menuTop, menuItem)]);
  await chooser.setFiles({ name, mimeType: "text/plain", buffer });
}

function fiberWallModel() {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [
      { id: "C30", E: 30_000_000, nu: 0.2, weight: 24 },
      { id: "R400", E: 200_000_000, nu: 0.3, weight: 0 },
    ],
    area_sections: [
      {
        id: "W250",
        type: "shell-thin",
        thickness: 0.25,
        material: "C30",
        property_type: "wall",
        wall_reinforcement: { vertical: 0.01, concrete: "C30", steel: "R400" },
      },
    ],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 2, y: 0, z: 0 },
      { id: "3", x: 2, y: 0, z: 3 },
      { id: "4", x: 0, y: 0, z: 3 },
    ],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: "fixed" },
    ],
    frames: [],
    areas: [{ id: "W1", nodes: ["1", "2", "3", "4"], section: "W250" }],
    load_patterns: [{ id: "DEAD", type: "dead", self_weight: 1 }],
    load_cases: [
      { id: "EXISTING_NL", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: { events: "on" } },
    ],
  };
}

test("import dialog lists converter warnings first before other rows, in en and id", async ({ page }) => {
  await openApp(page);
  await importFile(page, "warn_portal.e2k", portalWithWarnings());

  const report = page.getByRole("dialog", { name: /Import report: warn_portal\.e2k/ });
  await expect(report).toBeVisible({ timeout: 20_000 });

  const headings = await report.locator("h4").allInnerTexts();
  expect(headings.length).toBeGreaterThanOrEqual(2);
  expect(headings[0]).toBe("Warnings");
  expect(headings).toContain("Not converted");

  const firstListItems = await report.locator("ul.convert-report-list").first().locator("li").allInnerTexts();
  expect(firstListItems).toHaveLength(2);

  await report.getByRole("button", { name: "Close", exact: true }).click();
  await expect(report).toBeHidden();

  // Switch to Indonesian and re-import to verify Indonesian heading order.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await importFile(page, "warn_portal_id.e2k", portalWithWarnings(), "Berkas", "Impor…");
  const idReport = page.getByRole("dialog", { name: /warn_portal_id\.e2k/ });
  await expect(idReport).toBeVisible({ timeout: 20_000 });
  const idHeadings = await idReport.locator("h4").allInnerTexts();
  expect(idHeadings[0]).toBe("Peringatan");
  expect(idHeadings).toContain("Tidak dikonversi");
  await idReport.getByRole("button", { name: "Tutup", exact: true }).click();
});

test("new nonlinear static case in fiber-wall model defaults to events off while existing case stays unchanged", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "fiber-wall.json"), fiberWallModel());

  await menu(page, "Define", "Load Cases");
  const dlg = page.getByRole("dialog", { name: "Load Cases" });
  await expect(dlg).toBeVisible();

  // Existing nonlinear static case keeps events: "on".
  await dlg.getByRole("option", { name: "EXISTING_NL" }).click();
  await expect(dlg.getByLabel("Events")).toHaveValue("on");
  await expect(dlg).toContainText("Events off is recommended for models with many nonlinear elements.");

  // New nonlinear static case starts with events: "off".
  await dlg.getByRole("button", { name: "Add New" }).click();
  await dlg.getByLabel("Case type").selectOption("nonlinear");
  await expect(dlg.getByLabel("Events")).toHaveValue("off");
  await dlg.getByLabel("Name").fill("NEW_NL");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  const saved = await page.evaluate(() => window.__osab!.state().model.load_cases);
  const existingCase = saved.find((c: { id: string }) => c.id === "EXISTING_NL");
  const newCase = saved.find((c: { id: string }) => c.id === "NEW_NL");
  expect(existingCase?.nonlinear?.events).toBe("on");
  expect(newCase?.nonlinear?.events).toBe("off");

  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Verify Indonesian hint label.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Definisi", "Kasus Beban");
  const idDlg = page.getByRole("dialog", { name: "Kasus Beban" });
  await expect(idDlg).toBeVisible();
  await idDlg.getByRole("option", { name: "NEW_NL", exact: true }).click();
  await expect(idDlg).toContainText("Kejadian nonaktif disarankan untuk model dengan banyak elemen nonlinier.");
  await idDlg.getByRole("button", { name: "Tutup", exact: true }).click();
});
