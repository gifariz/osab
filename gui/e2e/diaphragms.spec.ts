// Rigid diaphragms by clicking: B50 and B51 are opened without diaphragm assignments, joints and floors are
// picked in plan views and given diaphragm D1 through Assign > Diaphragm, and every reference value is compared.

import { expect, test, type Page } from "@playwright/test";

import { bench, clickAt, menu, type Vec3, chooseTables, openApp, comparePublic } from "./helpers";

/** Plan view at height z (PageUp / PageDown through the stories). */
async function planAt(page: Page, z: number) {
  await page.getByRole("button", { name: "Plan" }).click();
  const at = () => page.evaluate(() => window.__osab!.state().view.at);
  while ((await at()) > z + 1e-9) await page.keyboard.press("PageDown");
  while ((await at()) < z - 1e-9) await page.keyboard.press("PageUp");
}

async function assign(page: Page, diaphragm: string) {
  await menu(page, "Assign", "Diaphragm");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Diaphragm", { exact: true }).selectOption(diaphragm);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/diaphragm-${diaphragm}.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await page.keyboard.press("Escape");
}

type Json = { id: string; diaphragm?: string };
const without = (m: { nodes: Json[]; areas?: Json[] }) => {
  const out = structuredClone(m);
  for (const o of [...out.nodes, ...(out.areas ?? [])]) delete o.diaphragm;
  return out;
};
const assigned = (list: Json[]) => list.filter((o) => o.diaphragm).map((o) => [o.id, o.diaphragm]);

test("rigid diaphragm B50 by clicking matches the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b50_rigid_diaphragm", "model.json");
  await page.evaluate((m) => window.__osab!.open(m, "b50.json"), without(model));

  // The four column tops: select all in the plan at 3.5 m.
  await planAt(page, 3.5);
  await page.keyboard.press("Control+a");
  await assign(page, "D1");
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(assigned(m.nodes)).toEqual(assigned(model.nodes));

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b50_rigid_diaphragm")).toBeGreaterThan(0);

  // Two joints restrained in UX at one level are refused.
  await page.keyboard.press("F4");
  await clickAt(page, [0, 0, 3.5]);
  await clickAt(page, [8, 0, 3.5]);
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Pinned" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("F5");
  await expect(page.getByText(/both restrained in UX, UY or RZ/).first()).toBeVisible();
});

test("diaphragms on meshed floors B51 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b51_floor_diaphragms", "model.json");
  await page.evaluate((m) => window.__osab!.open(m, "b51.json"), without(model));

  // The two floors of each story, clicked in its plan.
  for (const z of [3, 6, 9]) {
    await planAt(page, z);
    for (const x of [3, 9]) await clickAt(page, [x, 2.5, z] as Vec3);
    expect((await page.evaluate(() => window.__osab!.state().selection.areas)).length).toBe(2);
    await assign(page, "D1");
  }
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(assigned(m.areas)).toEqual(assigned(model.areas));

  // The Areas table names the diaphragm.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Areas"]);
  await expect(page.getByTestId("table-areas").locator("tbody tr").first()).toContainText("D1");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b51_floor_diaphragms")).toBeGreaterThan(0);
});

test("a joint is disconnected from its floors' diaphragm in Assign > Diaphragm; no diaphragm may be named disconnect", async ({ page }) => {
  await openApp(page);
  const model = bench("b50_rigid_diaphragm", "model.json");
  await page.evaluate((m) => window.__osab!.open(m, "b50.json"), model);
  await planAt(page, 3.5);
  await clickAt(page, [0, 0, 3.5]);
  const picked = await page.evaluate(() => window.__osab!.state().selection.nodes);
  expect(picked).toHaveLength(1);
  await assign(page, "disconnect");
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.nodes.find((n) => n.id === picked[0])!.diaphragm).toBe("disconnect");
  // The dialog shows it as Disconnect, and From floors writes nothing.
  await clickAt(page, [0, 0, 3.5]);
  await menu(page, "Assign", "Diaphragm");
  const dlg = page.getByRole("dialog");
  await expect(dlg.getByLabel("Diaphragm", { exact: true })).toHaveValue("disconnect");
  await expect(dlg.getByText(/keeps the selected joints out/)).toBeAttached();
  await dlg.getByLabel("Diaphragm", { exact: true }).selectOption({ label: "From floors" });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  expect((await page.evaluate(() => window.__osab!.state().model)).nodes.find((n) => n.id === picked[0])!.diaphragm).toBeUndefined();
  // Define > Diaphragms refuses the name.
  await menu(page, "Define", "Diaphragms");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Name", { exact: true }).fill("Disconnect");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText(/cannot be named "disconnect"/)).toBeVisible();
});
