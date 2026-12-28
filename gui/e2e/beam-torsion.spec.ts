// Analyze > Other Options, Beam Torsion, by clicking: three cantilever beams under a tip torque, concrete with a section
// torsion modifier of 1, concrete with 0.5 and steel. With the factor 0.1 only the first beam's torsional
// stiffness is cut (its tip rotation grows tenfold); the others keep theirs, and the run's notes say one
// concrete beam takes the factor.

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

const beam = (k: number, material: string, section: string) => ({ id: `B${k}`, type: "frame", nodes: [`${k}0`, `${k}1`], material, section });
const model = {
  dimension: "3D",
  units: { force: "kN", length: "m" },
  materials: [
    { id: "C30", E: 25e6, nu: 0.2, type: "concrete" },
    { id: "S355", E: 200e6, nu: 0.3, type: "steel" },
  ],
  sections: [
    { id: "R1", A: 0.12, I22: 1.6e-3, I33: 3.6e-3, J: 3e-3 },
    { id: "R05", A: 0.12, I22: 1.6e-3, I33: 3.6e-3, J: 3e-3, modifiers: { J: 0.5 } },
  ],
  nodes: [1, 2, 3].flatMap((k) => [
    { id: `${k}0`, x: 0, y: 2 * k, z: 3 },
    { id: `${k}1`, x: 4, y: 2 * k, z: 3 },
  ]),
  frames: [beam(1, "C30", "R1"), beam(2, "C30", "R05"), beam(3, "S355", "R1")],
  supports: [1, 2, 3].map((k) => ({ node: `${k}0`, fix: "fixed" })),
  load_patterns: [{ id: "T", type: "other", node_loads: [1, 2, 3].map((k) => ({ node: `${k}1`, mx: 10 })) }],
  load_cases: [{ id: "T", loads: [{ pattern: "T", scale: 1 }] }],
  mesh: "off",
};

/** Runs the model and gives each beam's tip rotation about its axis and the run's notes. */
async function run(page: Page) {
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  const r = (await page.evaluate(() => window.__osab!.allResults()))!;
  const c = r.cases.find((x) => x.id === "T")!;
  const rx = [1, 2, 3].map((k) => c.displacements.find((d) => d.node === `${k}1`)!.rx);
  return { rx, notes: r.notes };
}

test("the beam torsion factor acts on the concrete beam whose section's torsion modifier is 1 only", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "torsion.json"), model);
  const before = await run(page);
  expect(before.rx.every((v) => v > 0)).toBe(true);
  expect(before.notes.some((n) => n.includes("Beam torsion factor"))).toBe(false);

  // Beam Torsion is in Analyze > Other Options now, no longer in the Options menu.
  await page.locator(".menubar").getByRole("button", { name: "Options", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: /Beam Torsion/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await menu(page, "Analyze", "Other Options");
  const dlg = page.getByRole("dialog", { name: "Other Options" });
  await expect(dlg.getByRole("heading", { name: "Beam Torsion" })).toBeVisible();
  const on = dlg.getByLabel("Concrete beams whose section's torsion modifier is 1 take a torsion factor", { exact: true });
  await expect(dlg.locator(".hint").filter({ hasText: "Concrete beams" })).toContainText("times the frame's own torsion modifier");
  await on.check();
  await dlg.getByLabel("Torsion factor", { exact: true }).fill("0.1");
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/beam-torsion.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);
  expect(await page.evaluate(() => window.__osab!.state().model.beam_torsion_factor)).toBe(0.1);

  const after = await run(page);
  const ratio = after.rx.map((v, k) => v / before.rx[k]);
  expect(ratio[0]).toBeCloseTo(10, 6);
  expect(ratio[1]).toBeCloseTo(1, 9);
  expect(ratio[2]).toBeCloseTo(1, 9);
  expect(after.notes).toContain("Beam torsion factor 0.1: taken by 1 concrete beams (section torsion modifier 1)");
});
