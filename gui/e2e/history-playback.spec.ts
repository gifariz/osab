// A history case's deformed shape played (Display > Deformed, Animate): a two-mass frame under a ground
// acceleration with several kept steps; the browser plays the kept steps in time order, a step is drawn on demand
// the same each time (the frames of a later export), and Play runs through to the last step without a loop.

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("a history case's deformed shape plays through its steps", async ({ page }) => {
  await openApp(page);
  const values = Array.from({ length: 60 }, (_, i) => Math.sin(i * 0.3) * 0.2);
  await page.evaluate(
    (m) => window.__osab!.open(m, "history-play.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      masses: [{ node: "2", ux: 5, uy: 5 }, { node: "3", ux: 5, uy: 5 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
      monitors: [{ id: "roof", joint: "3", dof: "UX" }],
      time_functions: [{ id: "H", dt: 0.01, values }],
      history_cases: [{ id: "TH", type: "modal", loads: [{ dir: "X", function: "H", scale: 9.80665 }], steps: { count: 50, dt: 0.01 }, output: { snapshots: { times: [0.05, 0.1, 0.15, 0.2, 0.3, 0.4] } } }],
    },
  );
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["TH", "DEAD"], { timeout: 60_000 });
  await picker.selectOption("TH");
  expect(await page.evaluate(() => window.__osab!.state().display.mode)).toBe("deformed");

  // Animate on a history case: the playback's controls, over the kept steps in time order (the browser's).
  await page.getByLabel("Animate", { exact: true }).check();
  const playButton = page.getByRole("button", { name: "Play", exact: true });
  await expect(playButton).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText("In the browser only the steps that keep their values play")).toBeVisible();
  const p = await page.evaluate(() => {
    const s = window.__osab!.player();
    return { keptOnly: s.keptOnly, times: s.frames.map((f) => f.time), peak: s.peak, joints: s.joints.length };
  });
  expect(p.keptOnly).toBe(true);
  expect(p.times.length).toBeGreaterThanOrEqual(6);
  expect([...p.times].sort((a, b) => a - b)).toEqual(p.times);
  expect(p.peak).toBeGreaterThan(0);
  const n = p.times.length;
  const at = page.locator(".play-at");
  await expect(at).toContainText(`of ${n}), time `);

  // A step drawn on demand: the same picture each time, another step another picture (the shape moved, one scale).
  const canvas = page.locator("[data-testid=viewport] canvas").first();
  const drawn = async (k: number) => {
    expect(await page.evaluate((i) => window.__osab!.drawStep(i), k)).toBe(true);
    await expect(at).toContainText(`(${k + 1} of ${n})`);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    return canvas.screenshot();
  };
  const first = await drawn(0);
  const later = await drawn(3);
  const again = await drawn(0);
  expect(later.equals(first)).toBe(false);
  expect(again.equals(first)).toBe(true);
  // The slider draws a step too.
  await page.getByLabel("Step played").fill("2");
  await expect(at).toContainText(`(3 of ${n})`);

  // Play without a loop, fast: it runs to the last step and stops there.
  await page.getByLabel("Loop", { exact: true }).uncheck();
  await page.getByLabel("Speed", { exact: true }).selectOption({ label: "4 × real time" });
  await playButton.click();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible({ timeout: 20_000 });
  await expect(at).toContainText(`(${n} of ${n})`);
  expect(await page.evaluate(() => window.__osab!.player().playing)).toBe(false);

  // With a loop it keeps going: pause stops it.
  await page.getByLabel("Loop", { exact: true }).check();
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await page.waitForFunction(() => window.__osab!.player().index < window.__osab!.player().frames.length - 1, null, { timeout: 20_000 });
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.player().playing)).toBe(false);

  // Animate off: the playback closes, the shape picked is drawn as before.
  await page.getByLabel("Animate", { exact: true }).uncheck();
  await expect(playButton).toHaveCount(0);
  expect(await page.evaluate(() => window.__osab!.player().status)).toBe("idle");
});
