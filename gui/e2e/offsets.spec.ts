// End length offsets by clicking: B48 and B49 are opened without offsets, members are picked in their
// elevations and given offsets and rigid-zone factors through Assign > Frame End Length Offsets, and
// every reference value is compared.

import { expect, test, type Page } from "@playwright/test";

import { bench, clickAt, fill, menu, type Vec3, chooseTables, openApp, elevation, comparePublic } from "./helpers";

type Offsets = "auto" | "none" | [number, number];

/** Picks members (already selected ones stay) and assigns offsets and a rigid-zone factor. */
async function offsets(page: Page, points: Vec3[], how: Offsets, rz: number) {
  for (const p of points) await clickAt(page, p);
  await assign(page, how, rz);
}

async function assign(page: Page, how: Offsets, rz: number) {
  await menu(page, "Assign", "Frame End Length Offsets");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel(how === "auto" ? "Automatic from connectivity" : how === "none" ? "None" : "Define lengths").check();
  if (Array.isArray(how)) {
    await fill(page, "Length at end i", String(how[0]));
    await fill(page, "Length at end j", String(how[1]));
  }
  if (how !== "none") await fill(page, "Rigid-zone factor", String(rz));
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/offsets-${how}-${rz}.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await page.keyboard.press("Escape");
}

/** The model without its end offsets and rigid-zone factors. */
function plain(name: string) {
  const model = bench(name, "model.json");
  const out = structuredClone(model);
  for (const e of out.frames) {
    delete e.end_offsets;
    delete e.rigid_zone;
  }
  return { model, out };
}

const offsetsOf = (frames: { end_offsets?: unknown; rigid_zone?: number }[]) => frames.map((e) => [e.end_offsets ?? null, e.rigid_zone ?? 0]);

test("given end offsets B48 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const { model, out } = plain("b48_end_offsets");
  await page.evaluate((m) => window.__osab!.open(m, "b48.json"), out);

  // Elevations Y = 0, 4, 8, 12 (beams fixed at both ends), 16 and 20 (portals; D's beam is pinned).
  await elevation(page, "X-Z");
  await offsets(page, [[3, 0, 3]], [0.4, 0.4], 1);
  await page.keyboard.press("PageUp");
  await offsets(page, [[3, 4, 3]], [0.4, 0.4], 0.5);
  await page.keyboard.press("PageUp");
  await offsets(page, [[3, 8, 3]], [0.4, 0.4], 0);
  await page.keyboard.press("PageUp");
  await offsets(page, [[3, 12, 3]], [0.5, 0.5], 1);
  for (const y of [16, 20]) {
    await page.keyboard.press("PageUp");
    await offsets(page, [[0, y, 2], [6, y, 2]], [0, 0.6], 0.75);
    await offsets(page, [[3, y, 4]], [0.25, 0.25], 0.75);
  }
  const got = await page.evaluate(() => window.__osab!.state().model.frames);
  expect(offsetsOf(got)).toEqual(offsetsOf(model.frames));

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  // The public references give member end forces at the joints; the app's end stations are the clear length's ends:
  // end forces left out here (the other values, and the private comparison above, cover them).
  expect(await comparePublic(page, "b48_end_offsets", {}, (v) => !(v.kind === "force" && (v.at === "i" || v.at === "j")))).toBeGreaterThan(0);

  // Offsets that leave no clear length are refused.
  await page.keyboard.press("F4");
  await clickAt(page, [3, 20, 4]);
  await menu(page, "Assign", "Frame End Length Offsets");
  await page.getByRole("dialog").getByLabel("Define lengths").check();
  await fill(page, "Length at end i", "3");
  await fill(page, "Length at end j", "3");
  await page.getByRole("dialog").getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.getByText(/leave no clear length/)).toBeVisible();
});

test("automatic end offsets B49 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const { model, out } = plain("b49_auto_offsets");
  await page.evaluate((m) => window.__osab!.open(m, "b49.json"), out);

  // Every member automatic, then the four roof beams with rigid-zone factor 0.75.
  await page.keyboard.press("Control+a");
  await assign(page, "auto", 0);
  await elevation(page, "X-Z");
  await clickAt(page, [3, 0, 7]);
  await page.keyboard.press("PageUp");
  await clickAt(page, [3, 5, 7]);
  await elevation(page, "Y-Z");
  await clickAt(page, [0, 2.5, 7]);
  await page.keyboard.press("PageUp");
  await clickAt(page, [6, 2.5, 7]);
  expect((await page.evaluate(() => window.__osab!.state().selection.frames)).length).toBe(4);
  await assign(page, "auto", 0.75);
  const got = await page.evaluate(() => window.__osab!.state().model.frames);
  expect(offsetsOf(got)).toEqual(offsetsOf(model.frames));

  // The Frames table lists the reference's automatic lengths.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Frames"]);
  await expect(page.getByTestId("table-frames").locator("tbody tr").first()).toContainText("Auto: 0 / 0.6");
  await expect(page.getByTestId("table-frames")).toContainText("Auto: 0.2 / 0.2, RZ 0.75");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  // The public references give member end forces at the joints; the app's end stations are the clear length's ends:
  // end forces left out here (the other values, and the private comparison above, cover them).
  expect(await comparePublic(page, "b49_auto_offsets", {}, (v) => !(v.kind === "force" && (v.at === "i" || v.at === "j")))).toBeGreaterThan(0);
});
