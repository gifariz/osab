// Results display (docs/GUI_HANDOFF.md item 8): the scale of deformed shapes and diagrams is Auto or a number.

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("the results scale is Auto by default, or a number that multiplies the automatic size", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  const auto = page.getByLabel("Auto", { exact: true });
  const field = page.getByLabel("Display scale");
  await expect(auto).toBeChecked();
  await expect(field).toBeDisabled();
  await auto.uncheck();
  await field.fill("2.5");
  expect(await page.evaluate(() => window.__osab!.state().display.scale)).toBe(2.5);
  await auto.check();
  expect(await page.evaluate(() => window.__osab!.state().display.scale)).toBe(1);
  await expect(field).toHaveValue("1");
});

test("reactions are drawn by the components ticked", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await page.locator(".toolbar").getByRole("button", { name: "Reactions" }).click();
  const group = page.getByRole("group", { name: "Components" });
  const values = () => page.locator(".lbl-value").allTextContents();
  await expect.poll(async () => (await values()).join(" ")).toMatch(/FX/);
  await group.getByLabel("FX", { exact: true }).uncheck();
  await expect.poll(async () => (await values()).join(" ")).not.toMatch(/FX/);
  expect(await page.evaluate(() => window.__osab!.state().display.reactionComponents)).toEqual(["FY", "FZ", "MX", "MY", "MZ"]);
});

test("shell contours take a colour range, Auto by default", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b20.json"), bench("b20_ss_plate_thin", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await page.locator(".toolbar").getByRole("button", { name: "Shells" }).click();
  const legend = page.getByTestId("contour-legend");
  await expect(legend).toBeVisible();
  const auto = page.getByLabel("Colour range: Auto");
  await expect(auto).toBeChecked();
  await auto.uncheck();
  await page.getByLabel("Range min", { exact: true }).fill("-1");
  await page.getByLabel("Range max", { exact: true }).fill("2");
  const r = await page.evaluate(() => window.__osab!.state().display.contourRange);
  expect(r).not.toBeNull();
  expect(r!.max).toBeGreaterThan(r!.min);
  await expect(legend).toContainText("2");
  await auto.check();
  expect(await page.evaluate(() => window.__osab!.state().display.contourRange)).toBeNull();
});

test("the deformed shape colours its areas by a displacement", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b20.json"), bench("b20_ss_plate_thin", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await expect(page.getByTestId("contour-legend")).toHaveCount(0);
  await page.getByLabel("Area contours").selectOption("UZ");
  const legend = page.getByTestId("contour-legend");
  await expect(legend).toBeVisible();
  await expect(legend.locator(".legend-unit")).toHaveText("mm");
  await page.getByLabel("Area contours").selectOption("none");
  await expect(page.getByTestId("contour-legend")).toHaveCount(0);
});
