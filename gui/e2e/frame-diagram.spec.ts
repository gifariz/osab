// The member force diagram's hover values and its frame diagram window, on B02 (a 6 m simply supported beam of two
// 3 m frames under 12 kN/m; EI = 40,000 kN·m²). At 1.5 m along frame 1: V2 = 12 x - 36 = -18 kN, M3 = 36 x - 6 x²
// = 40.5 kN·m, deflection w x (L³ - 2 L x² + x³) / 24 EI = 3.607 mm down; frame 1's ends hold 36 kN at I and 54 kN·m at J.

import { expect, test } from "@playwright/test";

import { bench, openApp, screen } from "./helpers";

test("hovering a force diagram shows a station's value; right-click opens the frame's diagram window", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b02.json"), bench("b02_simple_beam_udl", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "forces", component: "M3" }));
  // Show values is off unless the user ticked it.
  await expect(page.getByLabel("Show values", { exact: true })).not.toBeChecked();
  expect(await page.locator(".lbl-value").count()).toBe(0);

  // Hovering on the member at 1.5 m: that output station's value.
  const p = await screen(page, [1.5, 0, 0]);
  await page.mouse.move(p.x - 30, p.y + 40);
  await page.mouse.move(p.x, p.y);
  const tip = page.getByTestId("station-value");
  await expect(tip).toContainText("Frame 1");
  await expect(tip).toContainText(/1\.5\d* m from end I/);
  await expect(tip).toContainText(/M3 40\.5/);

  // Right-click the beam: its diagram window, the case shown, the major plane.
  await page.mouse.click(p.x, p.y, { button: "right" });
  const dlg = page.getByRole("dialog", { name: /Diagram for Beam 1/ });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByLabel("Case shown")).toHaveValue("LC1");
  await expect(dlg.getByLabel("Component", { exact: true })).toHaveValue("major");
  await expect(dlg.getByRole("button", { name: "I-End" })).toBeEnabled();
  const panels = dlg.locator(".fd-panel");
  await expect(panels).toHaveCount(4);
  // Show Max: the moment's largest is at frame 1's end J (54 kN·m at 3 m).
  await expect(panels.nth(2).locator(".fd-box")).toContainText(/Max 54(\.0+)? kN·m at 3(\.0+)? m/);
  // The equivalent loads: 12 kN/m along the span, 36 kN up at end I, 54 kN·m at end J.
  await expect(panels.nth(0)).toContainText(/12(\.0+)? kN\/m/);
  await expect(panels.nth(0).locator(".fd-box")).toContainText(/End I: 36(\.0+)? kN/);
  await expect(panels.nth(0).locator(".fd-box")).toContainText(/End J moment: 54(\.0+)? kN·m/);

  // A typed location: every box gives the value there.
  await dlg.getByRole("radio", { name: "Scroll for Values" }).check();
  await dlg.getByLabel("Location", { exact: true }).fill("1.5");
  await expect(panels.nth(1).locator(".fd-box")).toContainText(/-18(\.0+)? kN at 1\.5/);
  await expect(panels.nth(2).locator(".fd-box")).toContainText(/40\.5\d* kN·m at 1\.5/);
  // Deflection relative to the beam's ends (the default), then absolute: 3.607 mm down.
  await expect(dlg.getByRole("radio", { name: "Relative to Beam Ends" })).toBeChecked();
  await dlg.getByRole("radio", { name: "Absolute" }).check();
  await expect(panels.nth(3).locator(".fd-box")).toContainText(/3\.60[67]\d* mm|0\.00360[67]/);
  await expect(panels.nth(3)).toContainText("I End Jt: 1");
  // I-End moves the cursor to the clear part's start.
  await dlg.getByRole("button", { name: "I-End" }).click();
  await expect(dlg.getByLabel("Location", { exact: true })).toHaveValue("0");

  await dlg.getByRole("button", { name: "Done", exact: true }).click();
  await expect(dlg).toHaveCount(0);
});
