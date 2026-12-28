// Display > Export Animation: a history case's playback exported as a short WebM, a GIF and (where the browser has an
// H.264 encoder) an MP4; each file is downloaded (the browser), not empty and starts with its format's header. A
// mode shape's swing gives whole cycles of frames; the settings are kept and Reset to defaults brings them back.

import fs from "node:fs";

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

const MODEL = {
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
  time_functions: [{ id: "H", dt: 0.01, values: Array.from({ length: 60 }, (_, i) => Math.sin(i * 0.3) * 0.2) }],
  history_cases: [{ id: "TH", type: "modal", loads: [{ dir: "X", function: "H", scale: 9.80665 }], steps: { count: 50, dt: 0.01 }, output: { snapshots: { times: [0.05, 0.1, 0.15, 0.2, 0.3, 0.4] } } }],
};

/** Exports with the dialog's settings and gives the downloaded file's bytes. */
async function exported(page: Page, name: RegExp): Promise<Buffer> {
  const dlg = page.getByRole("dialog");
  const download = page.waitForEvent("download", { timeout: 60_000 });
  await dlg.getByRole("button", { name: "Export…", exact: true }).click();
  const d = await download;
  expect(d.suggestedFilename()).toMatch(name);
  const bytes = fs.readFileSync(await d.path());
  await expect(dlg.locator(".anim-result")).toContainText("Saved");
  return bytes;
}

test("a history case's playback exported as WebM, GIF and MP4; a mode's swing in whole cycles", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "export.json"), MODEL);
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["TH", "DEAD"], { timeout: 60_000 });
  await picker.selectOption("TH");
  await page.getByLabel("Animate", { exact: true }).check();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible({ timeout: 30_000 });
  const times = await page.evaluate(() => window.__osab!.player().frames.map((f) => f.time));
  const n = times.length;

  await menu(page, "Display", "Export Animation");
  const dlg = page.getByRole("dialog");
  await expect(dlg).toContainText("Export Animation");
  // Small and short: 320 x 240, 10 frames a second, the whole case at twice real time.
  await dlg.getByLabel("Size", { exact: true }).selectOption("custom");
  await dlg.getByLabel("Width (px)").fill("320");
  await dlg.getByLabel("Height (px)").fill("240");
  await dlg.getByLabel("Frames a second").fill("10");
  await dlg.getByLabel("Speed (× real time)").fill("0.5");
  await dlg.getByLabel("Case and time at the bottom").check();
  // The plan: the kept steps from the first to the last at half speed, a frame every 0.1 s of file.
  await expect(dlg.getByLabel("First step")).toHaveValue("1");
  await expect(dlg.getByLabel("Last step")).toHaveValue(String(n));
  await expect(dlg.locator(".anim-estimate")).toContainText(`${Math.floor(((times[n - 1] - times[0]) / 0.5) * 10 + 1e-9) + 1} frames of 320 × 240`);

  const webm = await exported(page, /^TH\.webm$/);
  expect(webm.length).toBeGreaterThan(500);
  expect([...webm.subarray(0, 4)]).toEqual([0x1a, 0x45, 0xdf, 0xa3]);
  // The playback is left at the step it showed.
  expect(await page.evaluate(() => window.__osab!.player().playing)).toBe(false);

  await dlg.getByLabel("Format", { exact: true }).selectOption("gif");
  // A GIF's own default rate is 15; the rate set stays.
  await expect(dlg.getByLabel("Frames a second")).toHaveValue("10");
  await dlg.getByLabel("Colours").fill("32");
  await dlg.getByLabel("Dithering").check();
  const gif = await exported(page, /^TH\.gif$/);
  expect(gif.length).toBeGreaterThan(500);
  expect(gif.subarray(0, 6).toString("latin1")).toBe("GIF89a");

  // MP4 needs an H.264 encoder: exported where the browser has one, else the window says so.
  await dlg.getByLabel("Format", { exact: true }).selectOption("mp4");
  const h264 = await page.evaluate(async () => {
    if (typeof VideoEncoder === "undefined") return false;
    for (const codec of ["avc1.640034", "avc1.4d0034", "avc1.420034", "avc1.640028", "avc1.4d0028", "avc1.42001f"]) {
      const r = await VideoEncoder.isConfigSupported({ codec, width: 320, height: 240, framerate: 10, bitrate: 500_000, avc: { format: "avc" } }).catch(() => null);
      if (r?.supported) return true;
    }
    return false;
  });
  if (h264) {
    const mp4 = await exported(page, /^TH\.mp4$/);
    expect(mp4.subarray(4, 8).toString("latin1")).toBe("ftyp");
  } else {
    await expect(dlg.getByText("This computer has no H.264 encoder for MP4")).toBeVisible();
    await expect(dlg.getByRole("button", { name: "Export…", exact: true })).toBeDisabled();
  }

  // The settings are kept; Reset to defaults brings them back.
  expect(await page.evaluate(() => window.__osab!.prefs().animationExport?.width)).toBe(320);
  await dlg.getByRole("button", { name: "Reset to defaults", exact: true }).click();
  await expect(dlg.getByLabel("Format", { exact: true })).toHaveValue("webm");
  await expect(dlg.getByLabel("Size", { exact: true })).toHaveValue("view");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // A mode shape's swing: whole cycles (2 of 1.6 s at 30 frames a second: 96 frames).
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "modes", animate: true }));
  await menu(page, "Display", "Export Animation");
  await expect(dlg.getByLabel("Cycles")).toHaveValue("2");
  await expect(dlg.locator(".anim-estimate")).toContainText("96 frames");
  await dlg.getByLabel("Size", { exact: true }).selectOption("custom");
  await dlg.getByLabel("Width (px)").fill("160");
  await dlg.getByLabel("Height (px)").fill("120");
  await dlg.getByLabel("Cycles").fill("1");
  const swing = await exported(page, /\.webm$/);
  expect([...swing.subarray(0, 4)]).toEqual([0x1a, 0x45, 0xdf, 0xa3]);
});
