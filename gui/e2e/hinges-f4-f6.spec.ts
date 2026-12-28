// Isotropic hysteresis on frame hinges and plastic links,
// F6 frame hinge negative_limit fields, validation, no-op Apply, and Indonesian labels.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("F4 isotropic hysteresis and F6 negative_limit on hinge & link forms, no-op Apply, and Indonesian labels", async ({ page }) => {
  await openApp(page);

  // 1. Define > Frame Hinge Properties: isotropic hysteresis + negative_limit (ratio + relative_length).
  await menu(page, "Define", "Hinges");
  let dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Name", { exact: true }).fill("H_F4F6");
  await dlg.getByLabel("Default yield force / moment", { exact: true }).fill("150");
  await dlg.getByLabel("Hysteresis", { exact: true }).selectOption("isotropic");

  // Negative-stiffness limit fields visible for M3.
  await expect(dlg.getByLabel("Max stiffness ratio", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("Relative length (optional)", { exact: true })).toBeVisible();

  // Invalid ratio -> refused.
  await dlg.getByLabel("Max stiffness ratio", { exact: true }).fill("0");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByText(/ratio must be a number above 0/i)).toBeVisible();

  // Invalid relative_length > 1 -> refused.
  await dlg.getByLabel("Max stiffness ratio", { exact: true }).fill("0.15");
  await dlg.getByLabel("Relative length (optional)", { exact: true }).fill("1.2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByText(/relative length must be in \(0, 1\]/i)).toBeVisible();

  // Valid ratio + relative_length -> saved.
  await dlg.getByLabel("Relative length (optional)", { exact: true }).fill("0.1");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();

  // Switch to P -> negative_limit section hidden.
  await dlg.getByRole("button", { name: "Add New…", exact: true }).click();
  await dlg.getByLabel("Direction", { exact: true }).selectOption("P");
  await expect(dlg.getByLabel("Max stiffness ratio", { exact: true })).toBeHidden();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const savedHp = await page.evaluate(() => window.__osab!.state().model.hinge_properties!.find((p) => p.id === "H_F4F6")!);
  expect(savedHp.hysteresis).toBe("isotropic");
  expect(savedHp.negative_limit).toEqual({ ratio: 0.15, relative_length: 0.1 });

  // No-change Apply on Hinge Properties is a no-op (history length unchanged).
  const histBefore = await page.evaluate(() => window.__osab!.state().past.length);
  await menu(page, "Define", "Hinges");
  dlg = page.getByRole("dialog", { name: "Hinges" });
  await expect(dlg.getByLabel("Hysteresis", { exact: true })).toHaveValue("isotropic");
  await expect(dlg.getByLabel("Max stiffness ratio", { exact: true })).toHaveValue("0.15");
  await expect(dlg.getByLabel("Relative length (optional)", { exact: true })).toHaveValue("0.1");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  const histAfter = await page.evaluate(() => window.__osab!.state().past.length);
  expect(histAfter).toBe(histBefore);

  // 2. Define > Link Properties: plastic law with isotropic hysteresis + no-op Apply.
  await menu(page, "Define", "Link Properties");
  dlg = page.getByRole("dialog", { name: "Link Properties" });
  await dlg.getByLabel("Name", { exact: true }).fill("LP_ISO");
  await dlg.getByLabel("U1 in nonlinear cases", { exact: true }).selectOption("plastic");
  await dlg.getByLabel("Hysteresis", { exact: true }).selectOption("isotropic");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const savedLp = await page.evaluate(() => window.__osab!.state().model.link_properties!.find((p) => p.id === "LP_ISO")!);
  expect(savedLp.nonlinear?.U1?.law).toBe("plastic");
  if (savedLp.nonlinear?.U1?.law === "plastic") {
    expect(savedLp.nonlinear.U1.hysteresis).toBe("isotropic");
  }

  const linkHistBefore = await page.evaluate(() => window.__osab!.state().past.length);
  await menu(page, "Define", "Link Properties");
  dlg = page.getByRole("dialog", { name: "Link Properties" });
  await expect(dlg.getByLabel("Hysteresis", { exact: true })).toHaveValue("isotropic");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().past.length)).toBe(linkHistBefore);

  // 3. Indonesian labels check.
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Definisi", "Sendi");
  dlg = page.getByRole("dialog", { name: "Sendi" });
  await expect(dlg.getByLabel("Histeresis", { exact: true }).locator('option[value="isotropic"]')).toHaveText("Isotropik");
  await expect(dlg.getByLabel("Rasio kekakuan maks.", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("Panjang relatif (opsional)", { exact: true })).toBeVisible();
  await dlg.getByRole("button", { name: "Tutup", exact: true }).click();
});
