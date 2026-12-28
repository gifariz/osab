// Click test for S5 concrete creep, shrinkage, and strength gain:
// a column added and loaded at 28 days, holds of 30 and 970 days,
// configured in the forms, run in the app, and matched against the CLI solver.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { expect, test, type Page } from "@playwright/test";

import { withFileFormat } from "../src/model/io/normalize";
import { menu, openApp } from "./helpers";
import { findOsabCli } from "./osabCli";

function makeColumnBase() {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "CONC", type: "concrete", E: 30e6, nu: 0.2, fc: 30e3, weight: 0 }],
    sections: [
      {
        id: "COL",
        shape: { type: "rectangle", depth: 0.4, width: 0.4 },
        A: 0.16,
        I22: 0.0021333333333333334,
        I33: 0.0021333333333333334,
        J: 0.0036053333333333334,
        As2: 0.13333333333333333,
        As3: 0.13333333333333333,
      },
    ],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 4 },
    ],
    supports: [{ node: "1", fix: "fixed" }],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "CONC", section: "COL" }],
    groups: [{ id: "COL_G", frames: ["C1"] }],
    monitors: [{ id: "TOP_UZ", joint: "2", dof: "UZ" }],
    load_patterns: [
      {
        id: "DL",
        point_loads: [{ node: "2", fz: -1000 }],
      },
    ],
    load_cases: [],
  };
}

function solveWithCli(modelObj: unknown) {
  const cli = findOsabCli();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "osab-creep-"));
  try {
    const mPath = path.join(dir, "model.json");
    const rPath = path.join(dir, "results.json");
    fs.writeFileSync(mPath, JSON.stringify(modelObj), "utf8");
    execFileSync(cli.bin, ["solve", mPath, "-o", rPath, "--memory", "4"], { stdio: "pipe" });
    return JSON.parse(fs.readFileSync(rPath, "utf8")) as {
      cases: Array<{
        id: string;
        step?: number | string;
        displacements: Array<{ node: string; uz: number }>;
        frames: Array<{ element: string; stations: Array<{ P: number }> }>;
      }>;
    };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

async function runAndWait(page: Page) {
  await page.keyboard.press("F5");
  const runAnyway = page.getByRole("button", { name: "Run Anyway" });
  const done = page.waitForFunction(() => !window.__osab!.state().running && window.__osab!.state().results !== null, {
    timeout: 60_000,
  });
  await Promise.race([
    done,
    runAnyway
      .waitFor({ state: "visible", timeout: 5_000 })
      .then(() => runAnyway.click())
      .catch(() => {}),
  ]);
  await done;
}

function expectCloseRel(actual: number, expected: number, rel = 1e-8) {
  const tol = Math.max(1e-12, Math.abs(expected) * rel);
  expect(Math.abs(actual - expected)).toBeLessThanOrEqual(tol);
}

test("concrete column added at 28 days with 30 and 970 day holds: forms, run, CLI parity, and days plot", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "creep-col.json"), makeColumnBase());

  // 1. Enable Time properties on CONC in Define > Materials.
  await menu(page, "Define", "Materials");
  const mdlg = page.getByRole("dialog", { name: "Materials" });
  await mdlg.getByLabel("Materials").selectOption("CONC");
  const timeFs = mdlg.locator("fieldset", { hasText: "Time properties" });
  await timeFs.getByRole("checkbox").first().check();
  await timeFs.getByRole("checkbox", { name: "Strength gain", exact: true }).check();
  await timeFs.getByRole("checkbox", { name: "Creep", exact: true }).check();
  await timeFs.getByRole("checkbox", { name: "Shrinkage", exact: true }).check();
  await expect(timeFs.locator("svg.spectrum-plot")).toBeVisible();
  await mdlg.getByRole("button", { name: "Apply", exact: true }).click();
  await mdlg.getByRole("button", { name: "Close", exact: true }).click();

  // 2. Set Notional size and Bars for creep on COL in Define > Frame Sections.
  await menu(page, "Define", "Frame Sections");
  const sdlg = page.getByRole("dialog", { name: "Frame Sections" });
  await sdlg.locator("select").first().selectOption("COL");
  await sdlg.getByLabel("Notional size").fill("200");
  await sdlg.getByLabel("Bars for creep: area").fill("16");
  await sdlg.getByLabel("Bars for creep: modulus").fill("200000");
  await sdlg.getByRole("button", { name: "Apply", exact: true }).click();
  // The section is saved when the solver has given its numbers, which takes a moment on a busy PC.
  await expect.poll(() => page.evaluate(() => window.__osab!.state().model.sections[0].notional_size ?? 0)).toBeCloseTo(0.2, 6);
  await sdlg.getByRole("button", { name: "Close", exact: true }).click();

  // 3. Create staged case CREEP with time effects in Define > Load Cases.
  await menu(page, "Define", "Load Cases");
  const ldlg = page.getByRole("dialog", { name: "Load Cases" });
  await ldlg.getByRole("button", { name: "Add New" }).click();
  await ldlg.getByLabel("Case type", { exact: true }).selectOption("stages");
  await ldlg.getByLabel("Name", { exact: true }).fill("CREEP");
  await ldlg.getByLabel("Creep, shrinkage and strength gain (materials with time properties)").check();
  await ldlg.getByLabel("Time steps per stage with days").fill("4");

  // Stage 1: LOAD, 30 days, add COL_G at age 28 days, load DL on all.
  await ldlg.getByLabel("Stage 1 name").fill("LOAD");
  await ldlg.getByLabel("Stage 1 days").fill("30");
  await ldlg.getByRole("button", { name: "Stage 1: add Add" }).click();
  await ldlg.getByLabel("Stage 1 Add 1 group").selectOption("COL_G");
  await ldlg.getByLabel("Stage 1 Add 1 age").fill("28");
  await ldlg.getByRole("button", { name: "Stage 1: add Load" }).click();
  await ldlg.getByLabel("Stage 1 Load 1 pattern").selectOption("DL");
  await ldlg.getByLabel("Stage 1 Load 1 on").selectOption("all");

  // Stage 2: HOLD, 970 days (total 1000 days).
  await ldlg.getByRole("button", { name: "Add stage" }).click();
  await ldlg.getByLabel("Stage 2 name").fill("HOLD");
  await ldlg.getByLabel("Stage 2 days").fill("970");

  await ldlg.getByLabel("Results of every stage").check();
  await ldlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(ldlg.getByRole("heading", { name: "Load case CREEP" })).toBeVisible({ timeout: 30_000 });
  await ldlg.getByRole("button", { name: "Close", exact: true }).click();

  // Verify model state built by the forms.
  const builtModel = await page.evaluate(() => window.__osab!.state().model);
  expect(builtModel.materials[0].time?.code).toBe("ceb-fip-90");
  expect(builtModel.sections[0].notional_size).toBeCloseTo(0.2, 6);
  expect(builtModel.sections[0].reinforcement?.area).toBeCloseTo(0.0016, 8);
  expect(builtModel.sections[0].reinforcement?.E).toBeCloseTo(200e6, 4);
  expect(builtModel.load_cases[0].nonlinear?.time_effects).toBe(true);
  expect(builtModel.load_cases[0].nonlinear?.time_steps).toBe(4);
  expect(builtModel.load_cases[0].nonlinear?.stages?.[0].add?.[0].age).toBe(28);
  expect(builtModel.load_cases[0].nonlinear?.stages?.[0].days).toBe(30);
  expect(builtModel.load_cases[0].nonlinear?.stages?.[1].days).toBe(970);

  // 4. Run in the app.
  await runAndWait(page);

  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["CREEP"], { timeout: 30_000 });
  await page.getByLabel("Value", { exact: true }).selectOption("step");
  const stageSelect = page.getByLabel("Stage", { exact: true });
  await expect(stageSelect.locator("option")).toHaveText(["LOAD, day 30", "HOLD, day 1000"]);

  // 5. Compare every saved step against the CLI solver.
  const appResults = await page.evaluate(() => window.__osab!.allResults({ kinds: ["primary", "frames"], shapes: false }));
  expect(appResults).not.toBeNull();
  const appSteps = appResults!.cases
    .filter((c) => c.id === "CREEP" && typeof c.step === "number")
    .sort((a, b) => (a.step as number) - (b.step as number));
  expect(appSteps.length).toBeGreaterThanOrEqual(2);

  const cliResults = solveWithCli(withFileFormat(builtModel));
  const cliSteps = cliResults.cases
    .filter((c) => c.id === "CREEP" && typeof c.step === "number")
    .sort((a, b) => (a.step as number) - (b.step as number));
  expect(appSteps.length).toBe(cliSteps.length);

  appSteps.forEach((ac, i) => {
    const cc = cliSteps[i];
    const appUz = ac.displacements.find((d) => d.node === "2")!.uz;
    const cliUz = cc.displacements.find((d) => d.node === "2")!.uz;
    expectCloseRel(appUz, cliUz);

    const appP = ac.frames.find((f) => f.element === "C1")!.stations[0].P;
    const cliP = cc.frames.find((f) => f.element === "C1")!.stations[0].P;
    expectCloseRel(appP, cliP);
  });

  // Shortening grows over the 30-day and 970-day holds (creep + shrinkage).
  const firstUz = appSteps[0].displacements.find((d) => d.node === "2")!.uz;
  const lastUz = appSteps[appSteps.length - 1].displacements.find((d) => d.node === "2")!.uz;
  expect(lastUz).toBeLessThan(firstUz * 1.5);

  // 6. Open Display > Histories and verify the plot uses Days as its horizontal axis.
  await menu(page, "Display", "Histories");
  const hdlg = page.getByRole("dialog", { name: "Histories" });
  await expect(hdlg.getByText("Time (days)")).toBeVisible();
  await hdlg.getByRole("button", { name: "Close", exact: true }).click();
});

test("emptied bars, an unticked fiber wall and hidden bars: the area section form writes what it shows", async ({ page }) => {
  const curve = (f: number) => ({ points: [[-0.002, -f], [0, 0], [0.002, f]], hysteresis: "kinematic" });
  const model = {
    ...makeColumnBase(),
    materials: [
      { id: "CONC", type: "concrete", E: 30e6, nu: 0.2, fc: 30e3, weight: 0, nonlinear: { ...curve(30e3), hysteresis: "concrete" } },
      { id: "BAR", type: "steel", E: 200e6, nu: 0.3, weight: 0, nonlinear: curve(400e3) },
    ],
    area_sections: [
      {
        id: "W",
        type: "shell-thin",
        material: "CONC",
        thickness: 0.3,
        property_type: "wall",
        creep_reinforcement: { vertical: 0.01, horizontal: 0.004 },
        wall_reinforcement: { vertical: 0.005, concrete: "CONC", steel: "BAR", fibers: { concrete: 7, steel: 6 } },
      },
      { id: "S", type: "shell-thin", material: "CONC", thickness: 0.2, creep_reinforcement: { vertical: 0.02 } },
    ],
  };
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "bars.json"), model);
  await menu(page, "Define", "Area Sections");
  const dlg = page.getByRole("dialog", { name: "Area Sections" });
  await dlg.locator("select").first().selectOption("W");
  await expect(dlg.getByLabel("Vertical ratio")).toHaveValue("0.01");
  await dlg.getByLabel("Vertical ratio").fill("");
  await dlg.getByLabel("Horizontal ratio").fill("");
  await dlg.getByLabel("Fiber wall (nonlinear vertical reinforcement)").uncheck();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.locator("select").first().selectOption("S");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const saved = await page.evaluate(() => window.__osab!.state().model.area_sections);
  const wall = saved.find((s) => s.id === "W")!;
  expect("creep_reinforcement" in wall).toBe(false);
  expect("wall_reinforcement" in wall).toBe(false);
  expect(saved.find((s) => s.id === "S")!.creep_reinforcement).toEqual({ vertical: 0.02 });
});
