// The colours of a contour as drawn are the legend's: a wall's forces, flat and unlit, are read back pixel by pixel in each of
// the legend's 15 colours, on the screen and in a picture of the view (what the report, Copy Picture and exports take).

import { expect, test, type Page } from "@playwright/test";

import { openApp, screen } from "./helpers";

/** How far a drawn colour may be from the legend's, per channel of 0 to 255: rounding to whole numbers on the way, no more. */
const TOLERANCE = 2;

const MODEL = {
  materials: [{ id: "S", E: 200e6, nu: 0.3, weight: 77 }],
  area_sections: [{ id: "W", type: "shell-thin", material: "S", thickness: 0.05 }],
  nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
  areas: [{ id: "A1", nodes: ["1", "4", "3", "2"], section: "W" }],
  supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
  load_patterns: [{ id: "DEAD", type: "dead", self_weight: 1 }],
  load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
};

/** The colour range that puts every value from `lo` to `hi` into colour `k` of the legend, counted from its low end. */
function rangeOf(k: number, lo: number, hi: number) {
  const band = 4 * (hi - lo);
  const mid = (lo + hi) / 2;
  // The first and the last colour are for values outside the range.
  const min = k === 0 ? mid + band : k === 14 ? mid - 14 * band : mid - (k - 0.5) * band;
  return { min, max: min + 13 * band };
}

/** The colour most pixels have on the screen around a point of the page (the mesh's lines are the others). */
async function onScreen(page: Page, at: { x: number; y: number }): Promise<number[]> {
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const png = await page.screenshot({ clip: { x: at.x - 8, y: at.y - 8, width: 16, height: 16 } });
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [image.width, image.height];
    const g = canvas.getContext("2d")!;
    g.drawImage(image, 0, 0);
    const px = g.getImageData(0, 0, canvas.width, canvas.height).data;
    const count = new Map<string, number>();
    for (let i = 0; i < px.length; i += 4) {
      const c = `${px[i]},${px[i + 1]},${px[i + 2]}`;
      count.set(c, (count.get(c) ?? 0) + 1);
    }
    return [...count].sort((a, b) => b[1] - a[1])[0][0].split(",").map(Number);
  }, png.toString("base64"));
}

test("a contour is drawn in the legend's colours, on the screen and in pictures", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "contour-colors.json"), MODEL);
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "shells", caseId: "DEAD", shellComponent: "F22" }));
  const [lo, hi] = await page.evaluate(async () => {
    const v = (await window.__osab!.allResults())!.cases[0].shells!.flatMap((s) => s.corners.map((c) => c.F22));
    return [Math.min(...v), Math.max(...v)];
  });
  expect(hi).toBeGreaterThan(lo);

  const point: [number, number, number] = [1.9, 0, 1.4];
  const at = await screen(page, point);
  const swatches = page.getByTestId("contour-legend").locator(".swatch");
  await expect(swatches).toHaveCount(15);
  // The legend's colours from its low end up, as the page shows them.
  const legend = (await swatches.evaluateAll((l) => l.map((x) => getComputedStyle(x).backgroundColor.match(/\d+/g)!.map(Number)))).reverse();
  const off: string[] = [];
  for (let k = 0; k < 15; k++) {
    await page.evaluate((contourRange) => window.__osab!.state().setDisplay({ contourRange }), rangeOf(k, lo, hi));
    const drawn = { screen: await onScreen(page, at), picture: await page.evaluate((p) => window.__osab!.pixelAt(p, 1), point) };
    for (const [where, c] of Object.entries(drawn)) {
      if (!c || c.some((x, i) => Math.abs(x - legend[k][i]) > TOLERANCE)) off.push(`${where}: ${c} instead of ${legend[k]}`);
    }
  }
  expect(off).toEqual([]);
});
