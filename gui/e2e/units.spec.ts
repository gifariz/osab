// Display units: the B05 portal frame built by clicking with US and with MKS units chosen in File > New
// Model, every value typed in those units. The stored model is still in kN and m, so its results must
// match B05's reference values as before; tables show the chosen units.

import { expect, test, type Page } from "@playwright/test";

import { clickAt, fill, menu, addPattern, noSelfWeight, chooseTables, openApp, elevation, newModelSteps, comparePublic } from "./helpers";


// Exact unit definitions, written out here independently of the app's unit table.
const ft = 0.3048, inch = 0.0254, mm = 0.001;
const kip = 4.4482216152605, tonf = 9.80665;

interface System {
  name: "US" | "MKS";
  distance: number; // display unit of coordinates, in m
  section: number; // display unit of section dimensions (A in its square, I and J in its fourth power), in m
  force: number; // in kN
  forceUnit: string;
}

const SYSTEMS: System[] = [
  { name: "US", distance: ft, section: inch, force: kip, forceUnit: "kip" },
  { name: "MKS", distance: 1, section: mm, force: tonf, forceUnit: "tonf" },
];

/** A base value as typed text in display units (full precision). */
const typed = (v: number, unit: number) => String(v / unit);

async function buildB05(page: Page, s: System) {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page, s.name);
  await fill(page, "X grid spacings", typed(6, s.distance));
  await fill(page, "Y grid spacings", "");
  await fill(page, "Story heights", typed(4, s.distance));
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.getByRole("combobox", { name: "Units" })).toHaveValue(s.name);
  await noSelfWeight(page);
  await elevation(page, "X-Z");
  await menu(page, "Analyze", "Analysis Options");
  await page.getByRole("dialog").getByLabel(/Plane frame in X-Z/).check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Define", "Frame Sections");
  const addSection = async (name: string, a: number, i33: number, i22: number, j: number) => {
    const [a2, l4] = [s.section ** 2, s.section ** 4];
    await page.getByRole("dialog").getByRole("button", { name: "Add New…" }).click();
    await fill(page, "Name", name);
    await page.getByRole("dialog").getByLabel("Section shape").selectOption("general");
    await fill(page, "Area A", typed(a, a2));
    await fill(page, "I33 (about local 3, major)", typed(i33, l4));
    await fill(page, "I22 (about local 2, minor)", typed(i22, l4));
    await fill(page, "Torsion constant J", typed(j, l4));
    await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
  };
  await addSection("COL", 0.012, 1.5e-4, 5e-5, 2e-6);
  await addSection("BEAM", 0.008, 2.5e-4, 4e-5, 1e-6);
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  await addPattern(page, "WIND", "Wind");

  // Joints are clicked at their positions in the view (metres in the scene).
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("COL");
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [0, 0, 4]);
  await page.keyboard.press("Enter");
  await page.getByLabel("Draw section").selectOption("BEAM");
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 4]);
  await page.keyboard.press("Enter");
  await page.getByLabel("Draw section").selectOption("COL");
  await clickAt(page, [6, 0, 0]);
  await clickAt(page, [6, 0, 4]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [6, 0, 0]);
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Fixed" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // DEAD: 15 kN/m on the beam; WIND: 10 kN at the top left joint, typed in the system's units.
  await clickAt(page, [3, 0, 4]);
  await menu(page, "Assign", "Frame Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("DEAD");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load w", typed(15, s.force / s.distance));
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");
  await clickAt(page, [0, 0, 4]);
  await menu(page, "Assign", "Joint Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("WIND");
  await fill(page, "FX", typed(10, s.force));
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");
}

for (const s of SYSTEMS) {
  test(`portal frame B05 built in ${s.name} units matches the reference values`, async ({ page }) => {
    await buildB05(page, s);

    // The stored model is B05 in kN and m, up to round-off of the typed values.
    const m = await page.evaluate(() => window.__osab!.state().model);
    expect(m.gui?.units).toBe(s.name);
    const close = (a: number, b: number) => expect(Math.abs(a - b)).toBeLessThan(1e-9 * Math.max(1, Math.abs(b)));
    for (const [n, x, z] of [["1", 0, 0], ["2", 0, 4], ["3", 6, 4], ["4", 6, 0]] as const) {
      const node = m.nodes.find((k) => k.id === n)!;
      close(node.x, x);
      close(node.z, z);
    }
    const col = m.sections.find((x) => x.id === "COL")!;
    close(col.A, 0.012);
    close(col.I33, 1.5e-4);
    const dead = m.load_patterns.find((c) => c.id === "DEAD")!.frame_loads[0];
    close(dead.type === "uniform" ? dead.w : NaN, -15);
    close(m.load_patterns.find((c) => c.id === "WIND")!.node_loads[0].fx!, 10);

    await page.keyboard.press("F5");
    await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.");
    const elementId: Record<string, string> = { "1": "M1", "2": "M2", "3": "M3" };
    expect(await comparePublic(page, "b05_portal_frame", { node: (id) => id, element: (id) => elementId[id] })).toBeGreaterThan(0);

    // Tables in the chosen units: B05's 10.7893 kN reaction in kip or tonf.
    await page.keyboard.press("Control+t");
    await chooseTables(page, ["Joint Reactions"]);
    const table = page.getByTestId("table-reactions");
    await expect(table).toContainText(`FX (${s.forceUnit})`);
    const fz = await page.evaluate(async () => (await window.__osab!.allResults())!.cases.find((c) => c.id === "DEAD")!.reactions[0].fz);
    await expect(table).toContainText(String(Number((fz / s.force).toPrecision(6))));
  });
}
