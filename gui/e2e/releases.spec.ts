// End releases by clicking: B46 is opened without releases, members are picked in the elevations at
// Y = 0, 10 and 20 and given their releases through Assign > Frame Releases, and every reference value is
// compared.

import { expect, test, type Page } from "@playwright/test";

import { bench, clickAt, menu, type Vec3, openApp, elevation, comparePublic } from "./helpers";

async function release(page: Page, points: Vec3[], how: (dlg: ReturnType<Page["getByRole"]>) => Promise<void>) {
  for (const p of points) await clickAt(page, p);
  expect((await page.evaluate(() => window.__osab!.state().selection.frames)).length).toBe(points.length);
  await menu(page, "Assign", "Frame Releases");
  const dlg = page.getByRole("dialog");
  await how(dlg);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/releases-${points.length}.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await page.keyboard.press("Escape");
}

test("end releases B46 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b46_end_releases", "model.json");
  const plain = structuredClone(model);
  for (const e of plain.frames) delete e.releases;
  await page.evaluate((m) => window.__osab!.open(m, "b46.json"), plain);

  // Y = 0: the two beams and the brace are pinned.
  await elevation(page, "X-Z");
  await release(page, [[3, 0, 4], [9, 0, 4], [3, 0, 2]], (dlg) => dlg.getByRole("button", { name: "Pinned" }).click());
  // Y = 10: the hinge at the end of B3; Y = 20: B5's torsion at its start.
  await page.keyboard.press("PageUp");
  await release(page, [[2, 10, 3]], (dlg) => dlg.getByLabel("Release M3 at End (end j)").check());
  await page.keyboard.press("PageUp");
  await release(page, [[1.5, 20, 3]], (dlg) => dlg.getByLabel("Release T at Start (end i)").check());

  const got = await page.evaluate(() => window.__osab!.state().model.frames.map((e) => e.releases ?? null));
  expect(got).toEqual(model.frames.map((e: { releases?: unknown }) => e.releases ?? null));

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b46_end_releases")).toBeGreaterThan(0);

  // An unstable set is refused with the reference's reason.
  await page.keyboard.press("F4");
  await page.keyboard.press("PageDown");
  await page.keyboard.press("PageDown");
  await clickAt(page, [3, 0, 4]);
  await menu(page, "Assign", "Frame Releases");
  await page.getByRole("dialog").getByLabel("Release T at Start (end i)").check();
  await page.getByRole("dialog").getByLabel("Release T at End (end j)").check();
  await page.getByRole("dialog").getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.getByText(/T released at both ends would make the member unstable/)).toBeVisible();
});
