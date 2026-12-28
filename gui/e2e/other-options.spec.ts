// Analyze > Other Options, the comparison rules, by clicking: one box for the model-wide simplified rules (not in
// Analysis Options). Checking it writes every rule's own key (the chord from joint to joint, the drawing-only
// insertion offsets, no drilling, no edge constraints, walls without Poisson, the frame mass at the pieces in every
// mass source); unchecking leaves them all out. A file with only some of them (here the chord over the flexible
// length and walls without Poisson) opens with the box mixed and the list of those on, and keeps them unchanged
// through OK; checking the box then sets them all.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

const BOX = "Comparison rules: elements and joints modelled the simplified way";

test("the comparison rules are one box in Other Options: checked sets every rule, unchecked clears them", async ({ page }) => {
  await openApp(page);
  await menu(page, "Analyze", "Analysis Options");
  const ao = page.getByRole("dialog", { name: "Analysis Options" });
  await expect(ao).toBeVisible();
  await expect(ao.getByText("Poisson", { exact: false })).toHaveCount(0);
  await ao.getByRole("button", { name: "Cancel", exact: true }).click();

  await menu(page, "Analyze", "Other Options");
  const dlg = page.getByRole("dialog", { name: "Other Options" });
  await expect(dlg.getByRole("heading", { name: "Simplified element and modelling rules" })).toBeVisible();
  await expect(dlg.getByRole("radio")).toHaveCount(0);
  await expect(dlg.getByLabel(BOX)).not.toBeChecked();
  await dlg.getByLabel(BOX).check();
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/other-options.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.p_delta?.geometric_stiffness).toBe("chord-joint-to-joint");
  expect(m.insertion_offsets).toBe("drawing-only");
  expect(m.drilling_stiffness).toBe("off");
  expect(m.edge_ties).toBe("off");
  expect(m.wall_poisson).toBe("off");
  expect(m.mass_source?.frame_mass).toBe("pieces");
  expect(m.beam_torsion_factor).toBeUndefined();

  // Shown checked again; unchecked: every key left out of the model.
  await menu(page, "Analyze", "Other Options");
  const again = page.getByRole("dialog", { name: "Other Options" });
  await expect(again.getByLabel(BOX)).toBeChecked();
  await again.getByLabel(BOX).uncheck();
  await again.getByRole("button", { name: "OK", exact: true }).click();
  await expect(again).toHaveCount(0);
  const off = await page.evaluate(() => window.__osab!.state().model);
  for (const key of ["p_delta", "insertion_offsets", "drilling_stiffness", "edge_ties", "wall_poisson", "mass_source"] as const) {
    expect(off[key], key).toBeUndefined();
  }
});

test("a file with some of the rules opens mixed, keeps them through OK, and takes them all when checked", async ({ page }) => {
  await openApp(page);
  const p_delta = { method: "loads", loads: [{ pattern: "Dead", scale: 1 }], geometric_stiffness: "chord-only" };
  await page.evaluate((pd) => {
    const m = JSON.parse(JSON.stringify(window.__osab!.state().model));
    window.__osab!.open({ ...m, p_delta: pd, wall_poisson: "off" }, "some-rules.json");
  }, p_delta);
  await menu(page, "Analyze", "Other Options");
  let dlg = page.getByRole("dialog", { name: "Other Options" });
  await expect(dlg.getByLabel(BOX)).toHaveJSProperty("indeterminate", true);
  const mixed = dlg.getByTestId("comparison-mixed");
  await expect(mixed.getByRole("listitem")).toHaveText([
    "geometric stiffness from the chord over the flexible length (between the rigid zones of the end offsets)",
    "walls without Poisson coupling",
  ]);
  // OK with the box as it was: nothing written.
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.p_delta).toEqual(p_delta);
  expect(m.wall_poisson).toBe("off");
  expect(m.drilling_stiffness).toBeUndefined();

  // Checked: every rule, the chord from joint to joint in place of the other, the P-Delta load kept.
  await menu(page, "Analyze", "Other Options");
  dlg = page.getByRole("dialog", { name: "Other Options" });
  await dlg.getByLabel(BOX).click();
  await expect(dlg.getByLabel(BOX)).toBeChecked();
  await expect(dlg.getByTestId("comparison-mixed")).toHaveCount(0);
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toHaveCount(0);
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.p_delta).toEqual({ ...p_delta, geometric_stiffness: "chord-joint-to-joint" });
  expect(m.drilling_stiffness).toBe("off");
  expect(m.mass_source?.frame_mass).toBe("pieces");
});
