// Area contours on a mode shape (Display > Mode Shape, Area contours): a frame with a wall, its first mode a sway;
// with the shape drawn at a tiny scale (so it hardly moves), the wall's middle is coloured differently at the two
// ends of the swing (the sway's direction, UX or UY, changes sign) and the same at one end twice; the legend reads
// in the shape's own values.

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("a mode's contours of one direction follow the swing", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "mode-contours.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      area_sections: [{ id: "W", type: "shell-thin", material: "S", thickness: 0.05 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      areas: [{ id: "A1", nodes: ["1", "4", "3", "2"], section: "W" }],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      masses: [{ node: "2", ux: 5, uy: 5 }, { node: "3", ux: 5, uy: 5 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
    },
  );
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  // The first mode, at a tiny scale; its swing is what moves the colours.
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "modes", modeNumber: 1, scale: 1e-6 }));
  // The direction the mode sways in at the roof (X or Y): its contour changes sign with the swing.
  const dir = await page.evaluate(() => {
    const d = window.__osab!.state().results!.modal!.modes[0].shape.find((x) => x.node === "3")!;
    return Math.abs(d.ux) >= Math.abs(d.uy) ? "UX" : "UY";
  });
  await page.getByLabel("Area contours").selectOption(dir);
  const legend = page.getByTestId("contour-legend");
  await expect(legend).toBeVisible();
  await expect(legend).toContainText("Shape values");
  // The window explains the numbers (shown with the panel's help on).
  await expect(page.getByText(/the shape's own values/)).toHaveCount(1);

  const mid: [number, number, number] = [2, 0, 1.5];
  const at = (f: number) => page.evaluate(([p, s]) => window.__osab!.pixelAt(p as [number, number, number], s as number), [mid, f] as const);
  const plus = await at(1);
  const minus = await at(-1);
  expect(plus).not.toBeNull();
  expect(minus).not.toEqual(plus);
  expect(await at(1)).toEqual(plus);
  // A quarter of the way (f = 0) the shape is at rest: the colour of nought, between the two.
  expect(await at(0)).not.toEqual(plus);
});
