// Response spectrum by clicking: B64's spectrum functions, its twenty spectrum cases (every modal and
// directional rule, angles, eccentricity) and its combinations are made in the Define dialogs, then every
// reference value is compared (story drifts, story forces and base reactions too) and the new tables are
// read. B63's ASCE 7-16 functions are made in the functions dialog and its cases compared. ASCE 7-22 and KDS 41 17 00
// functions are made in the dialog and kept as typed.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, fill, menu, chooseTables, openApp, comparePublic } from "./helpers";
import type { LoadCombination, SpectrumCase, SpectrumFunction } from "../src/model/types";

const shots = process.env.OSAB_SHOTS;

/** A function as the app keeps it: the default damping (0.05) left out. */
const kept = (f: SpectrumFunction) => {
  const { damping, ...rest } = f;
  return damping === undefined || damping === 0.05 ? rest : f;
};

async function defineFunction(page: Page, f: SpectrumFunction) {
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", f.id);
  if (f.asce7_16) {
    const a = f.asce7_16;
    await dlg.getByLabel("Function type").selectOption("asce");
    await fill(page, "Ss", String(a.ss));
    await fill(page, "S1", String(a.s1));
    await fill(page, "TL", String(a.tl));
    await dlg.getByLabel("Site class").selectOption(a.site_class);
  } else await dlg.getByLabel("Period (s)   Value").fill(f.points!.map((p) => p.join("\t")).join("\n"));
  await fill(page, "Damping ratio", String(f.damping ?? 0.05));
  await expect(dlg.getByRole("img", { name: "Spectrum function plot" })).toBeVisible();
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByRole("heading", { name: `Function ${f.id}` })).toBeVisible();
}

async function defineCase(page: Page, c: SpectrumCase) {
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type").selectOption("spectrum");
  await fill(page, "Name", c.id);
  for (let i = 0; i < c.loads.length; i++) {
    const l = c.loads[i];
    if (i > 0) await dlg.getByRole("button", { name: "Add Row" }).click();
    await dlg.getByLabel(`Direction ${i + 1}`).selectOption(l.dir);
    await dlg.getByLabel(`Function ${i + 1}`).selectOption(l.function);
    await dlg.getByLabel(`Scale factor ${i + 1}`).fill(String(l.scale));
    await dlg.getByLabel(`Angle (°) ${i + 1}`).fill(String(l.angle ?? 0));
  }
  if (c.damping !== undefined) await fill(page, "Damping ratio", String(c.damping));
  if (c.modal_combination) await dlg.getByLabel("Modal combination").selectOption(c.modal_combination);
  if (c.directional_combination) await dlg.getByLabel("Directional combination").selectOption(c.directional_combination);
  if (c.directional_combination === "absolute") await fill(page, "Absolute factor", String(c.abs_factor ?? 1));
  if (c.eccentricity) await fill(page, "Eccentricity ratio", String(c.eccentricity));
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByRole("heading", { name: `Response spectrum case ${c.id}` })).toBeVisible();
}

async function defineCombo(page: Page, c: LoadCombination) {
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", c.id);
  await dlg.getByLabel("Combination type").selectOption(c.type);
  for (let i = 0; i < c.items.length; i++) {
    if (i > 0) await dlg.getByRole("button", { name: "Add Row" }).click();
    const it = c.items[i];
    await dlg.getByLabel(`Load case / combination ${i + 1}`).selectOption(it.case ? `case:${it.case}` : `combo:${it.combo}`);
    await dlg.getByLabel(`Scale factor ${i + 1}`).fill(String(it.scale));
  }
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByRole("heading", { name: `Combination ${c.id}` })).toBeVisible();
}

const close = (page: Page) => page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

test("B64: spectrum functions, cases and combinations made by clicking match the reference values; story tables", async ({ page }) => {
  const bench = (f: string) => benchFile("b64_spectrum_building", f);
  await openApp(page);
  const model = bench("model.json");
  const { spectrum_functions: functions, spectrum_cases: cases, load_combinations: combos } = model;
  delete model.spectrum_functions;
  delete model.spectrum_cases;
  delete model.load_combinations;
  delete model.modal; // the first spectrum case turns it on (12 modes, as B64 has)
  await page.evaluate((m) => window.__osab!.open(m, "b64.json"), model);

  await menu(page, "Define", "Response Spectrum Functions");
  for (const f of functions) await defineFunction(page, f);
  if (shots) await page.screenshot({ path: `${shots}/spectrum-functions.png` });
  await close(page);

  await menu(page, "Define", "Load Cases");
  await expect(page.getByRole("dialog").getByText(/turns it on with 12 modes/)).toHaveCount(0); // a static case is shown first
  for (const c of cases) await defineCase(page, c);
  if (shots) await page.screenshot({ path: `${shots}/spectrum-case.png` });
  await close(page);

  await menu(page, "Define", "Load Combinations");
  for (const c of combos) await defineCombo(page, c);
  await close(page);

  const defined = await page.evaluate(() => window.__osab!.state().model);
  expect(defined.modal).toEqual({ id: "Modal", modes: 12 });
  expect(defined.spectrum_functions).toEqual(functions.map(kept));
  expect(defined.spectrum_cases).toEqual(cases);

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");

  // Tables: spectrum cases in the model tables; base reactions of every case; story results per case.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Response Spectrum Cases", "Base Reactions"]);
  const dlg = page.getByRole("dialog");
  await expect(dlg.getByTestId("table-spectrumCases").locator("tbody tr")).toHaveCount(cases.reduce((n: number, c: SpectrumCase) => n + c.loads.length, 0));
  await dlg.getByRole("button", { name: "Base Reactions" }).click();
  await expect(dlg.getByTestId("table-baseReactions").locator("tbody tr")).toHaveCount(await page.evaluate(() => window.__osab!.state().results!.cases.length));
  // The tree's Structure Output group ticks all four of its tables; XE alone.
  await dlg.getByRole("button", { name: "Choose Tables…" }).click();
  await chooseTables(page, ["Structure Output", "Joint Drifts"], ["XE"]);
  await dlg.getByRole("button", { name: "Story Drifts" }).click();
  await expect(dlg.getByTestId("table-storyDrifts").locator("tbody tr")).toHaveCount(4);
  await expect(dlg.getByText(/every value is a size/)).toBeAttached();
  await dlg.getByRole("button", { name: "Story Forces" }).click();
  await expect(dlg.getByTestId("table-storyForces").locator("tbody tr")).toHaveCount(4);
  await dlg.getByRole("button", { name: "Joint Drifts" }).click();
  await expect(dlg.getByTestId("table-jointDrifts").locator("tbody tr").first()).toBeVisible();
  if (shots) await page.screenshot({ path: `${shots}/spectrum-tables.png` });
  await close(page);

  // A function a case uses cannot be deleted; the modal case cannot be turned off.
  await menu(page, "Define", "Response Spectrum Functions");
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(page.getByText(/is used by response spectrum cases/)).toBeVisible();
  await close(page);

  // Load cases to run. Every case is finished; deleting LAT's results deletes C1's (it uses LAT); the
  // settings change no results.
  await menu(page, "Analyze", "Load Cases to Run");
  const run = page.getByRole("dialog");
  const row = (id: string) => run.getByRole("row").filter({ has: page.getByRole("cell", { name: id, exact: true }) });
  const status = async (id: string) => (await row(id).getByRole("cell").nth(2).textContent())?.trim();
  const caseIds = () => page.evaluate(() => window.__osab!.state().results?.cases.map((c) => c.id) ?? []);
  /** Starts a run with `start` and waits for its results (the status bar may still show the last run's message). */
  const rerun = async (start: () => Promise<void>) => {
    const before = await page.evaluate(() => window.__osab!.state().resultsRun);
    await start();
    await expect.poll(() => page.evaluate(() => window.__osab!.state().resultsRun)).toBeGreaterThan(before);
    await expect(page.getByRole("status")).toContainText("Analysis complete");
  };
  expect(await status("LAT")).toBe("Finished");
  await row("LAT").click();
  await run.getByRole("button", { name: "Delete Results of Selected" }).click();
  await expect(row("LAT").getByRole("cell").nth(2)).toHaveText("Not run");
  expect(await caseIds()).not.toContain("C1");
  // LAT and the modal case off: the modal case runs anyway for the spectrum cases; C1 has no results.
  await run.getByLabel("Run LAT").uncheck();
  await run.getByLabel("Run Modal").uncheck();
  await expect(run.getByText(/The modal case Modal runs anyway/)).toBeVisible();
  await expect(run.getByText(/no results, because a case they use does not run: C1$/)).toBeVisible();
  if (shots) await page.screenshot({ path: `${shots}/run-cases.png` });
  await run.getByRole("button", { name: "OK" }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.not_run)).toEqual(["LAT", "Modal"]);
  expect(await caseIds()).toContain("DEAD");
  await rerun(() => page.keyboard.press("F5"));
  expect(await page.evaluate(() => !!window.__osab!.state().results!.modal)).toBe(true);
  expect(await caseIds()).not.toContain("LAT");
  expect(await caseIds()).not.toContain("C1");

  // DEAD off but finished, LAT on, Run Now: DEAD runs again so its results stay, and C1 is back.
  await menu(page, "Analyze", "Load Cases to Run");
  await run.getByLabel("Run DEAD").uncheck();
  await run.getByLabel("Run LAT").check();
  await rerun(() => run.getByRole("button", { name: "Run Now" }).click());

  // Ctrl+click selects two spectrum cases: their results and those of the combinations using them go.
  await menu(page, "Analyze", "Load Cases to Run");
  await row("X").click();
  await row("Y").click({ modifiers: ["Control"] });
  await run.getByRole("button", { name: "Delete Results of Selected" }).click();
  await expect(row("Y").getByRole("cell").nth(2)).toHaveText("Not run");
  expect(await status("X")).toBe("Not run");
  expect(await status("XY")).toBe("Finished");
  for (const id of ["X", "Y", "C_DX", "C_DmX", "C_XY", "C2"]) expect(await caseIds()).not.toContain(id);
  // Shift+click selects a range; the modal case's results take every spectrum case's with them.
  await row("DEAD").click();
  await row("Modal").click({ modifiers: ["Shift"] });
  await expect(row("LAT")).toHaveAttribute("aria-selected", "true");
  await row("Modal").click();
  await run.getByRole("button", { name: "Delete Results of Selected" }).click();
  await expect(row("XY").getByRole("cell").nth(2)).toHaveText("Not run");
  expect(await page.evaluate(() => window.__osab!.state().results!.modal)).toBeUndefined();
  expect(await status("DEAD")).toBe("Finished");

  // Nothing to run is refused.
  await run.getByRole("button", { name: "Run / Do Not Run All" }).click();
  await run.getByRole("button", { name: "Run / Do Not Run All" }).click();
  await run.getByRole("button", { name: "OK" }).click();
  await expect(page.getByText("At least one case must run.")).toBeVisible();
});

test("B63: ASCE 7-16 functions made in the dialog match the reference values", async ({ page }) => {
  const bench = (f: string) => benchFile("b63_spectrum_columns", f);
  await openApp(page);
  const model = bench("model.json");
  const functions: SpectrumFunction[] = model.spectrum_functions;
  delete model.spectrum_functions;
  await page.evaluate((m) => window.__osab!.open(m, "b63.json"), model);
  await menu(page, "Define", "Response Spectrum Functions");
  for (const f of functions) await defineFunction(page, f);
  // The coefficients of the last one (class C, Ss 1.6, S1 0.7): Fa 1.2, Fv 1.4.
  await expect(page.getByTestId("asce-values")).toContainText("Fa = 1.2, Fv = 1.4");
  if (shots) await page.screenshot({ path: `${shots}/spectrum-asce.png` });
  await close(page);
  expect(await page.evaluate(() => window.__osab!.state().model.spectrum_functions)).toEqual(functions.map(kept));
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  expect(await comparePublic(page, "b63_spectrum_columns")).toBeGreaterThan(0);
});

test("ASCE 7-22 and KDS 41 17 00 functions are made in the dialog and kept as typed", async ({ page }) => {
  await openApp(page);
  await menu(page, "Define", "Response Spectrum Functions");
  const dlg = page.getByRole("dialog");
  const add = async (id: string, set: () => Promise<void>) => {
    await dlg.getByRole("button", { name: "Add New…" }).click();
    await fill(page, "Name", id);
    await set();
    await expect(dlg.getByRole("img", { name: "Spectrum function plot" })).toBeVisible();
    await dlg.getByRole("button", { name: "Add", exact: true }).click();
    await expect(dlg.getByRole("heading", { name: `Function ${id}` })).toBeVisible();
  };
  await add("A22", async () => {
    await dlg.getByLabel("Function type").selectOption("asce22");
    await fill(page, "SDS", "1");
    await fill(page, "SD1", "0.6");
    await fill(page, "TL", "8");
    await dlg.getByLabel("Site class").selectOption("BC");
  });
  await add("MCE", async () => {
    await dlg.getByLabel("Function type").selectOption("asce22");
    await dlg.getByLabel("Spectrum", { exact: true }).selectOption("mce");
    await fill(page, "SMS", "1.5");
    await fill(page, "SM1", "0.9");
    await fill(page, "TL", "6");
  });
  await add("KZ", async () => {
    await dlg.getByLabel("Function type").selectOption("kds");
    await dlg.getByLabel("Site class").selectOption("S4");
    await fill(page, "TL", "6");
    // Zone I (S 0.22), site class S4: Fa 1.36, Fv 1.96.
    await expect(page.getByTestId("asce-values")).toContainText("Fa = 1.36, Fv = 1.96, SDS = 0.4987 g, SD1 = 0.2875 g");
  });
  await add("KS", async () => {
    await dlg.getByLabel("Function type").selectOption("kds");
    await dlg.getByLabel("Given").selectOption("s");
    await fill(page, "S", "0.18");
    await dlg.getByLabel("Site class").selectOption("S2");
    await dlg.getByLabel("Deep stiff site (Fv × 0.8)").check();
  });
  await add("KD", async () => {
    await dlg.getByLabel("Function type").selectOption("kds");
    await dlg.getByLabel("Given").selectOption("values");
    await fill(page, "SDS", "0.5");
    await fill(page, "SD1", "0.3");
  });
  await close(page);
  expect(await page.evaluate(() => window.__osab!.state().model.spectrum_functions)).toEqual([
    { id: "A22", asce7_22: { sds: 1, sd1: 0.6, tl: 8, site_class: "BC" } },
    { id: "MCE", asce7_22: { sms: 1.5, sm1: 0.9, tl: 6, site_class: "D" } },
    { id: "KZ", kds41_17_00: { zone: "I", site: "S4", tl: 6 } },
    { id: "KS", kds41_17_00: { s: 0.18, site: "S2", deep_stiff_site: true } },
    { id: "KD", kds41_17_00: { sds: 0.5, sd1: 0.3 } },
  ]);
});
