// Area contours while a history case plays (Display > Deformed, Area contours, Animate): a frame with a wall under a
// ground acceleration and several kept steps; with the shape drawn at a tiny scale (so it hardly moves), two steps
// colour the wall differently, while the legend keeps one range for the whole case.

import { expect, test } from "@playwright/test";

import { openApp, screen } from "./helpers";

test("area contours are recoloured at every played step on one range", async ({ page }) => {
  await openApp(page);
  const values = Array.from({ length: 60 }, (_, i) => Math.sin(i * 0.3) * 0.2);
  await page.evaluate(
    (m) => window.__osab!.open(m, "history-contours.json"),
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
      time_functions: [{ id: "H", dt: 0.01, values }],
      history_cases: [{ id: "TH", type: "modal", loads: [{ dir: "X", function: "H", scale: 9.80665 }], steps: { count: 50, dt: 0.01 }, output: { snapshots: { times: [0.05, 0.1, 0.15, 0.2, 0.3, 0.4] } } }],
    },
  );
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["TH", "DEAD"], { timeout: 60_000 });
  await picker.selectOption("TH");
  await page.getByLabel("Area contours").selectOption("UX");
  // The shape hardly moves: what changes between steps is the colour.
  await page.evaluate(() => window.__osab!.state().setDisplay({ scale: 1e-6 }));
  await page.getByLabel("Animate", { exact: true }).check();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible({ timeout: 30_000 });
  // One step readout while it plays: the player's (the results' Value, step box and Time slider step aside).
  await expect(page.locator(".steps-in-player")).toBeVisible();
  await expect(page.getByLabel("Time", { exact: true })).toHaveCount(0);
  await expect(page.getByLabel("Value", { exact: true })).toHaveCount(0);
  const legend = page.getByTestId("contour-legend");
  await expect(legend).toBeVisible();
  const ux = await page.evaluate(() => window.__osab!.player().ranges?.UX);
  expect(ux!.max).toBeGreaterThan(0);
  expect(ux!.min).toBeLessThan(0);

  // The wall's middle, a small patch of it, at two steps of different sign.
  const mid = await screen(page, [2, 0, 1.5]);
  const patch = async (k: number) => {
    expect(await page.evaluate((i) => window.__osab!.drawStep(i), k)).toBe(true);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    return page.screenshot({ clip: { x: mid.x - 6, y: mid.y - 6, width: 12, height: 12 } });
  };
  const legendText = await legend.textContent();
  const shots: Buffer[] = [];
  for (let k = 0; k < (await page.evaluate(() => window.__osab!.player().frames.length)); k++) shots.push(await patch(k));
  // At least two steps colour the wall differently; the legend's range stays.
  expect(shots.some((s) => !s.equals(shots[0]))).toBe(true);
  await expect(legend).toHaveText(legendText!);
});
