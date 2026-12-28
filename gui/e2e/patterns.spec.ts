// Load patterns by clicking. B57 is opened with its patterns'
// loads but without their types and self-weight multipliers, its load cases and its mass source: they are
// entered in Define > Load Patterns, Load Cases and Mass Sources. B58 is opened without its user wind loads:
// WX's are typed in the table, WY's pasted as from a spreadsheet. Every benchmark value is compared.

import { expect, test } from "@playwright/test";

import { bench, fill, menu, chooseTables, openApp, newModelSteps, comparePublic } from "./helpers";

test("load patterns and cases of B57 entered by clicking match the benchmark values", async ({ page }) => {
  await openApp(page);
  const model = bench("b57_load_patterns", "model.json");
  const plain = structuredClone(model);
  for (const p of plain.load_patterns) {
    p.type = "other";
    delete p.self_weight;
  }
  plain.load_cases = [];
  delete plain.mass_source;
  await page.evaluate((m) => window.__osab!.open(m, "b57.json"), plain);

  // Types and self-weight multipliers.
  const types: Record<string, string> = { dead: "Dead", "super-dead": "Super Dead", live: "Live", "roof-live": "Roof Live", wind: "Wind", seismic: "Seismic", other: "Other" };
  await menu(page, "Define", "Load Patterns");
  const dlg = page.getByRole("dialog");
  for (const p of model.load_patterns) {
    await dlg.getByLabel("Load patterns", { exact: true }).selectOption(p.id);
    await dlg.getByLabel("Type", { exact: true }).selectOption({ label: types[p.type] });
    await fill(page, "Self weight multiplier", String(p.self_weight ?? 0));
    await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  }
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Load cases: rows of pattern and scale factor (EMPTY has none).
  await menu(page, "Define", "Load Cases");
  for (const c of model.load_cases) {
    await dlg.getByRole("button", { name: "Add New…" }).click();
    await dlg.getByLabel("Name", { exact: true }).fill(c.id);
    const loads: { pattern: string; scale: number }[] = c.loads ?? [];
    if (!loads.length) await dlg.getByRole("button", { name: "Remove row 1" }).click();
    for (const [i, l] of loads.entries()) {
      if (i > 0) await dlg.getByRole("button", { name: "Add Row" }).click();
      await dlg.getByLabel(`Load pattern ${i + 1}`, { exact: true }).selectOption(l.pattern);
      await dlg.getByLabel(`Scale factor ${i + 1}`, { exact: true }).fill(String(l.scale));
    }
    await dlg.getByRole("button", { name: "Add", exact: true }).click();
  }
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/patterns-cases.png` });
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Mass from the patterns SDL x 1 and Live x 0.25.
  await menu(page, "Define", "Mass Sources");
  for (const [i, l] of model.mass_source.loads.entries()) {
    await dlg.getByRole("button", { name: "Add load pattern" }).click();
    await dlg.getByLabel(`Mass load pattern ${i + 1}`, { exact: true }).selectOption(l.pattern);
    await fill(page, `Mass scale ${i + 1}`, String(l.scale));
  }
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.load_patterns.map((p) => [p.id, p.type, p.self_weight ?? 0])).toEqual(
    model.load_patterns.map((p: { id: string; type: string; self_weight?: number }) => [p.id, p.type, p.self_weight ?? 0]),
  );
  expect(m.load_cases).toEqual(model.load_cases.map((c: { id: string; loads?: unknown[] }) => ({ id: c.id, loads: c.loads ?? [] })));
  expect(m.mass_source).toEqual(model.mass_source);

  // EMPTY applies no pattern: Check Model warns, the run goes on.
  await page.keyboard.press("F5");
  await expect(page.getByText("Load case EMPTY has no loads.")).toBeVisible();
  await page.getByRole("button", { name: "Run Anyway" }).click();
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b57_load_patterns")).toBeGreaterThan(0);
});

test("user wind loads of B58 typed and pasted match the benchmark values; diaphragms can be semi-rigid", async ({ page }) => {
  await openApp(page);
  const model = bench("b58_user_wind", "model.json");
  const plain = structuredClone(model);
  for (const p of plain.load_patterns) {
    delete p.auto;
    delete p.wind_loads;
  }
  await page.evaluate((m) => window.__osab!.open(m, "b58.json"), plain);
  const rows = (id: string) => model.load_patterns.find((p: { id: string }) => p.id === id).wind_loads as { story: string; diaphragm: string; fx?: number; fy?: number; mz?: number; x: number; y: number }[];

  await menu(page, "Define", "Load Patterns");
  const dlg = page.getByRole("dialog");
  // WX: rows typed (SI: kN, kN·m, m).
  await dlg.getByLabel("Load patterns", { exact: true }).selectOption("WX");
  await dlg.getByLabel("Automatic lateral loads").selectOption({ label: "User wind loads" });
  for (const [i, w] of rows("WX").entries()) {
    await dlg.getByRole("button", { name: "Add Row" }).click();
    await dlg.getByLabel(`Story ${i + 1}`, { exact: true }).selectOption(w.story);
    await dlg.getByLabel(`Diaphragm ${i + 1}`, { exact: true }).selectOption(w.diaphragm);
    for (const k of ["fx", "fy", "mz", "x", "y"] as const) await dlg.getByLabel(`${k === "x" || k === "y" ? k.toUpperCase() : k[0].toUpperCase() + k.slice(1)} ${i + 1}`, { exact: true }).fill(String(w[k] ?? 0));
  }
  await dlg.getByRole("button", { name: "Apply wind loads" }).click();
  // WY: rows pasted (tabs between the values, as copied from a spreadsheet).
  await dlg.getByLabel("Load patterns", { exact: true }).selectOption("WY");
  await dlg.getByLabel("Automatic lateral loads").selectOption({ label: "User wind loads" });
  await dlg.getByLabel(/Paste rows/).fill(rows("WY").map((w) => [w.story, w.diaphragm, w.fx ?? 0, w.fy ?? 0, w.mz ?? 0, w.x, w.y].join("\t")).join("\n"));
  await dlg.getByRole("button", { name: "Add pasted rows" }).click();
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/patterns-wind.png` });
  await dlg.getByRole("button", { name: "Apply wind loads" }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const m = await page.evaluate(() => window.__osab!.state().model);
  // Zero forces are left out of the file.
  const kept = (id: string) => rows(id).map((w) => Object.fromEntries(Object.entries(w).filter(([k, v]) => !(["fx", "fy", "mz"].includes(k) && v === 0))));
  for (const id of ["WX", "WY"]) expect(m.load_patterns.find((p) => p.id === id)).toMatchObject({ auto: "user-wind", wind_loads: kept(id) });

  // Semi-rigid on and off again (B58's diaphragm is rigid).
  await menu(page, "Define", "Diaphragms");
  await dlg.getByLabel("Semi-rigid (ties nothing)").check();
  expect((await page.evaluate(() => window.__osab!.state().model)).diaphragms).toEqual([{ id: "D1", semi_rigid: true }]);
  await dlg.getByLabel("Semi-rigid (ties nothing)").uncheck();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b58_user_wind")).toBeGreaterThan(0);
});

test("B59: wind settings chosen in the dialog, the centres table and the centres in plan view match the benchmark values", async ({ page }) => {
  await openApp(page);
  const model = bench("b59_diaphragm_centres", "model.json");
  const plain = structuredClone(model);
  for (const p of plain.load_patterns) {
    delete p.wind_point;
    delete p.wind_semi_rigid;
  }
  await page.evaluate((m) => window.__osab!.open(m, "b59.json"), plain);

  await menu(page, "Define", "Load Patterns");
  const dlg = page.getByRole("dialog");
  const settings: [string, string, string][] = [
    ["WSF", "Specified coordinates (X, Y)", "Into the floor at the point (by mass where it is off the floor)"],
    ["WSM", "Specified coordinates (X, Y)", "Spread over the diaphragm's joints by mass"],
    ["WSN", "Specified coordinates (X, Y)", "Through the joint nearest the centre of mass"],
  ];
  // WCM keeps the defaults: at the centre of mass, X and Y greyed out.
  await dlg.getByLabel("Load patterns", { exact: true }).selectOption("WCM");
  await expect(dlg.getByLabel("Load point")).toHaveValue("centre-of-mass");
  await expect(dlg.getByLabel("X 1", { exact: true })).toBeDisabled();
  for (const [id, point, semi] of settings) {
    await dlg.getByLabel("Load patterns", { exact: true }).selectOption(id);
    await dlg.getByLabel("Load point").selectOption({ label: point });
    await expect(dlg.getByLabel("X 1", { exact: true })).toBeEnabled();
    await dlg.getByLabel("On semi-rigid diaphragms").selectOption({ label: semi });
    await dlg.getByRole("button", { name: "Apply wind loads" }).click();
  }
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  for (const p of model.load_patterns) {
    const got = m.load_patterns.find((x) => x.id === p.id)!;
    expect([got.wind_point, got.wind_semi_rigid]).toEqual([p.wind_point, p.wind_semi_rigid]);
  }
  // Spread by mass with joint moments: chosen, then kept through saving and opening the file (not run here: B59
  // has no benchmark values for it).
  const moments = await page.evaluate(() => {
    const k = structuredClone(window.__osab!.state().model);
    k.load_patterns.find((p) => p.id === "WSM")!.wind_semi_rigid = "mass-moments";
    window.__osab!.open(JSON.parse(JSON.stringify(k)), "b59-moments.json");
    return window.__osab!.state().model.load_patterns.find((p) => p.id === "WSM")!.wind_semi_rigid;
  });
  expect(moments).toBe("mass-moments");
  await menu(page, "Define", "Load Patterns");
  await dlg.getByLabel("Load patterns", { exact: true }).selectOption("WSM");
  await expect(dlg.getByLabel("On semi-rigid diaphragms")).toHaveValue("mass-moments");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await page.evaluate((m) => window.__osab!.open(m, "b59.json"), model);

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b59_diaphragm_centres")).toBeGreaterThan(0);

  // The table, in SI (masses in kg).
  await page.keyboard.press("Control+t");
  await chooseTables(page, ["Centers of Mass and Rigidity"]);
  const table = page.getByTestId("table-centres");
  await expect(table).toContainText("Story2");
  await expect(table).toContainText("SR1");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  // Plan views of Story2 and Story1: the centres of mass and rigidity of D1, the centre of mass of SR1.
  await page.getByRole("button", { name: "Plan" }).click();
  const at = () => page.evaluate(() => window.__osab!.state().view.at);
  const labels = async () => (await page.locator(".lbl-centre").allTextContents()).sort();
  // Result views do not show them; the model view (after the run) does.
  await expect.poll(labels).toEqual([]);
  await page.locator(".toolbar").getByRole("button", { name: "Model" }).click();
  await expect.poll(labels).toEqual(["CM D1", "CR D1"]);
  while ((await at()) > 3.5 + 1e-9) await page.keyboard.press("PageDown");
  await expect.poll(labels).toEqual(["CM D1", "CM SR1", "CR D1"]);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/centres-plan.png` });
});

test("a new model: D1 is semi-rigid, new story joints and floors get it, typed joints are in the mesh", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Draw", "Joint by Coordinates");
  for (const [x, z] of [[1, 0], [1, 2], [1, 4]]) {
    await fill(page, "X", String(x));
    await fill(page, "Y", "0");
    await fill(page, "Z", String(z));
    await page.getByRole("dialog").getByRole("button", { name: "Add Joint" }).click();
  }
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.diaphragms).toEqual([{ id: "D1", semi_rigid: true }]);
  const story = (await page.evaluate(() => window.__osab!.state().model.gui!.grid!.stories)).map((s: { z: number }) => s.z);
  for (const n of m.nodes) {
    // Above the base on a story level: D1; every typed joint: in the mesh.
    const level = n.z > Math.min(...story) && story.includes(n.z);
    expect([n.diaphragm, n.in_mesh]).toEqual([level ? "D1" : undefined, true]);
  }
});
