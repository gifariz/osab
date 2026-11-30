// Shell stresses (ROADMAP 19w): the Results pane's shell components include stresses at the top and bottom faces
// (from the element's forces and its section's thickness), principal and von Mises stresses, and transverse shear.

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("B24's slab shows S11 at the bottom face in stress units; its range follows the forces and the thickness", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b24.json"), bench("b24_slab_on_columns", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await page.getByRole("button", { name: /Shells/ }).click();
  await page.getByLabel("Shell force component").selectOption({ label: "S11 stress, bottom" });
  const legend = page.getByTestId("contour-legend");
  await expect(legend.locator(".legend-unit")).toHaveText("MPa");
  // The range the legend spans: the corner stresses F11 / t + 6 M11 / t² of every element.
  const [lo, hi] = await page.evaluate(async () => {
    const r = (await window.__osab!.allResults())!;
    const m = window.__osab!.state().model;
    const c = r.cases.find((x) => x.shells?.length)!;
    const t = (area: string) => m.area_sections.find((s) => s.id === m.areas.find((a) => a.id === area)!.section)!.thickness!;
    const v = c.shells!.flatMap((s) => s.corners.map((k) => k.F11 / t(s.area) + (6 * k.M11) / t(s.area) ** 2));
    return [Math.min(...v), Math.max(...v)];
  });
  const shown = (await legend.locator(".legend-edges span").allTextContents()).map(Number);
  // kN/m² to MPa: / 1000.
  expect(Math.abs(shown[0] - hi / 1000)).toBeLessThan(Math.max(1e-3, Math.abs(hi / 1000) * 0.01));
  expect(Math.abs(shown[shown.length - 1] - lo / 1000)).toBeLessThan(Math.max(1e-3, Math.abs(lo / 1000) * 0.01));
});
