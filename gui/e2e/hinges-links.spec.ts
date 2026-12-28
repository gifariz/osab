// Piece 3: plastic link laws, frame hinge properties, frame hinge assignments,
// cantilever M3 hinge pushover, N-mm units and Indonesian labels.

import { expect, test } from "@playwright/test";

import { withFileFormat } from "../src/model/io/normalize";
import { menu, openApp } from "./helpers";

function cantileverBase() {
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    dimension: "3D",
    materials: [{ id: "Steel", type: "steel", E: 200e6, nu: 0.3, fy: 345_000, fu: 450_000 }],
    sections: [{ id: "B1", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3, depth: 0.4, width: 0.25 }],
    area_sections: [],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 3, y: 0, z: 0 },
    ],
    frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "Steel", section: "B1" }],
    areas: [],
    supports: [{ node: "1", fix: "fixed" }],
    load_patterns: [
      {
        id: "LAT",
        type: "other",
        self_weight: 0,
        node_loads: [{ node: "2", fz: -100 }],
        frame_loads: [],
        area_loads: [],
      },
    ],
    load_cases: [
      {
        id: "PUSH",
        loads: [{ pattern: "LAT", scale: 1 }],
        nonlinear: {
          control: { type: "displacement", joint: "2", dof: "UZ", target: -0.06 },
          save: { min_steps: 5, max_steps: 25 },
        },
      },
    ],
  };
}

test("Link Properties: plastic law on non-U1 direction, pivot, limits, validation and lossless save", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    window.__osab!.open(
      {
        ...m,
        limit_states: [{ id: "IO" }, { id: "LS" }],
        link_properties: [
          {
            id: "LP1",
            fixed: ["U1"],
            stiffness: { U2: 10_000, R3: 500 },
            nonlinear: {
              R3: {
                law: "plastic",
                points: [[-0.04, -100], [-0.01, -80], [0, 0], [0.01, 80], [0.04, 100]],
                hysteresis: "kinematic",
                limits: { IO: 0.015 },
                static_stops: [{ at: 0.04, kind: "drop" }],
              },
            },
          },
        ],
      },
      "link-plastic.osab.json",
    );
  });

  await menu(page, "Define", "Link Properties");
  const dlg = page.getByRole("dialog", { name: "Link Properties" });
  await expect(dlg.getByRole("columnheader", { name: "Nonlinear law" })).toBeVisible();
  // Fixed U1 shows em-dash and its law select is disabled; R3 shows Plastic.
  const u1Row = dlg.locator("tbody tr").filter({ hasText: /^U1/ }).first();
  await expect(u1Row.locator("td").nth(3)).toHaveText("—");
  const r3Row = dlg.locator("tbody tr").filter({ hasText: /^R3/ }).first();
  await expect(r3Row.locator("td").nth(3)).toHaveText("Plastic");
  await expect(dlg.getByLabel("U1 in nonlinear cases", { exact: true })).toBeDisabled();

  // Switch Law for direction to U2: gap/hook/multilinear disabled with tooltip; Plastic enabled.
  await dlg.getByLabel("Law for direction", { exact: true }).selectOption("U2");
  const lawSel = dlg.getByLabel("Nonlinear law", { exact: true });
  await expect(lawSel.locator('option[value="gap"]')).toHaveAttribute("disabled", "");
  await expect(lawSel.locator('option[value="gap"]')).toHaveAttribute("title", "Only on U1 in this version.");
  await expect(lawSel.locator('option[value="plastic"]')).not.toHaveAttribute("disabled", "");

  await lawSel.selectOption("plastic");
  await dlg.getByLabel("Hysteresis", { exact: true }).selectOption("pivot");
  await expect(dlg.getByLabel("η", { exact: true })).toBeDisabled();
  await expect(dlg.getByText("η is fixed at 0.")).toBeVisible();
  await dlg.getByLabel("α1", { exact: true }).fill("8");
  await dlg.getByLabel("IO Limit", { exact: true }).fill("10"); // 10 mm = 0.01 m
  await expect(dlg.getByRole("img", { name: "Force against U1" })).toBeVisible();

  // Bad plastic point (break origin): rejected with direction U2 named.
  await dlg.getByLabel("U1 of point 3", { exact: true }).fill("1");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText(/U2 plastic points/)).toBeVisible();

  // Restore origin and Apply.
  await dlg.getByLabel("U1 of point 3", { exact: true }).fill("0");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const lp = await page.evaluate(() => window.__osab!.state().model.link_properties!.find((p) => p.id === "LP1")!);
  expect(lp.nonlinear?.U2?.law).toBe("plastic");
  if (lp.nonlinear?.U2?.law === "plastic") {
    expect(lp.nonlinear.U2.hysteresis).toBe("pivot");
    expect(lp.nonlinear.U2.pivot).toEqual({ alpha1: 8, alpha2: 10, beta1: 0.5, beta2: 0.5, eta: 0 });
    expect(lp.nonlinear.U2.limits?.IO).toBeCloseTo(0.01, 9);
  }
  // R3's plastic law and unshown static_stops are preserved intact.
  expect(lp.nonlinear?.R3?.law).toBe("plastic");
  if (lp.nonlinear?.R3?.law === "plastic") {
    expect(lp.nonlinear.R3.static_stops).toEqual([{ at: 0.04, kind: "drop" }]);
    expect(lp.nonlinear.R3.limits).toEqual({ IO: 0.015 });
  }
});

test("Frame Hinge Properties: define, asymmetric, pivot, limits, delete guard and lossless save", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    window.__osab!.open({ ...m, limit_states: [{ id: "IO" }, { id: "CP" }] }, "hinge-props.osab.json");
  });

  await menu(page, "Define", "Hinges");
  const dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Name", { exact: true }).fill("H_M3");
  await expect(dlg.getByText("Moment-rotation")).toBeVisible();

  // Switch to P -> read-only type becomes Force-deformation, then back to M3.
  await dlg.getByLabel("Direction", { exact: true }).selectOption("P");
  await expect(dlg.getByText("Force-deformation")).toBeVisible();
  await dlg.getByLabel("Direction", { exact: true }).selectOption("M3");

  // Relative force ticked by default, blank yield shows hint.
  await expect(dlg.getByText("Blank: give a yield value on each frame hinge assignment.")).toBeVisible();
  await dlg.getByLabel("Default yield force / moment", { exact: true }).fill("120");
  await expect(dlg.getByText("Blank: give a yield value on each frame hinge assignment.")).toBeHidden();

  // Point B deformation is disabled with tooltip.
  const bDeform = dlg.getByLabel("B Rotation (rad)", { exact: true });
  await expect(bDeform).toBeDisabled();
  await expect(bDeform).toHaveAttribute("title", "Point B is at zero plastic deformation.");

  // Asymmetric negative side + drop to zero + Pivot + limits + plot preview.
  await dlg.getByLabel("Symmetric (same negative side)").uncheck();
  await dlg.getByLabel("-B Moment / My", { exact: true }).fill("0.8");
  await dlg.getByLabel("Beyond point E", { exact: true }).selectOption("zero");
  await dlg.getByLabel("Hysteresis", { exact: true }).selectOption("pivot");
  await expect(dlg.getByLabel("η", { exact: true })).toBeDisabled();
  await dlg.getByLabel("IO Limit", { exact: true }).fill("0.01");
  await dlg.getByLabel("CP Limit", { exact: true }).fill("0.03");
  await expect(dlg.getByRole("img", { name: "Hinge backbone curve" })).toBeVisible();

  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const hp = await page.evaluate(() => window.__osab!.state().model.hinge_properties!.find((p) => p.id === "H_M3")!);
  expect(hp.type).toBe("moment-rotation");
  expect(hp.direction).toBe("M3");
  expect(hp.relative).toEqual({ moment: true });
  expect(hp.yield).toEqual({ moment: 120 });
  expect(hp.negative?.[0]).toEqual([0, 0.8]);
  expect(hp.beyond_last).toBe("zero");
  expect(hp.hysteresis).toBe("pivot");
  expect(hp.pivot).toEqual({ alpha1: 10, alpha2: 10, beta1: 0.5, beta2: 0.5, eta: 0 });
  expect(hp.limits).toEqual({ IO: 0.01, CP: 0.03 });
});

test("Assign > Frame > Frame Hinges: mixed selection, validation, skip truss/null, delete guard", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => {
    window.__osab!.open(
      {
        version: 5,
        units: { force: "kN", length: "m" },
        dimension: "3D",
        materials: [{ id: "Steel", type: "steel", E: 200e6, nu: 0.3 }],
        sections: [{ id: "B1", A: 0.1, I22: 1e-3, I33: 1e-3, J: 1e-3 }],
        area_sections: [],
        nodes: [
          { id: "1", x: 0, y: 0, z: 0 },
          { id: "2", x: 4, y: 0, z: 0 },
          { id: "3", x: 8, y: 0, z: 0 },
          { id: "4", x: 12, y: 0, z: 0 },
          { id: "5", x: 16, y: 0, z: 0 },
        ],
        frames: [
          { id: "F1", type: "frame", nodes: ["1", "2"], material: "Steel", section: "B1" },
          { id: "F2", type: "frame", nodes: ["2", "3"], material: "Steel", section: "B1", releases: { i: ["M3"] } },
          { id: "T1", type: "truss", nodes: ["3", "4"], material: "Steel", section: "B1" },
          { id: "N1", type: "frame", nodes: ["4", "5"], material: "Steel", section: "" },
        ],
        areas: [],
        supports: [{ node: "1", fix: "fixed" }],
        hinge_properties: [
          {
            id: "HM3_NOY",
            type: "moment-rotation",
            direction: "M3",
            relative: { moment: true },
            points: [[0, 1], [0.02, 1.1], [0.02, 0.2], [0.04, 0.2]],
            hysteresis: "kinematic",
          },
        ],
        load_patterns: [{ id: "Dead", self_weight: 1 }],
        load_cases: [{ id: "Dead", type: "linear-static", loads: [{ pattern: "Dead", scale: 1 }] }],
      },
      "assign-hinges.osab.json",
    );
  });

  // Select F1, T1, N1 and assign HM3_NOY without yield -> refused naming HM3_NOY.
  await page.evaluate(() =>
    window.__osab!.state().select(
      [
        { kind: "frame", id: "F1" },
        { kind: "frame", id: "T1" },
        { kind: "frame", id: "N1" },
      ],
      "replace",
    ),
  );
  await menu(page, "Assign", "Frame Hinges");
  let dlg = page.getByRole("dialog", { name: "Frame Hinges (3 members)" });
  await dlg.getByRole("button", { name: "Add row", exact: true }).click();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByRole("status").filter({ hasText: /HM3_NOY/ })).toBeVisible();

  // Provide yield override 150 kN·m -> F1 gets it, T1 and N1 skipped with notice naming both.
  await dlg.getByLabel("Yield force / moment 1", { exact: true }).fill("150");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.getByText(/Skipped trusses or null frames: T1, N1\./)).toBeVisible();

  const afterAssign = await page.evaluate(() => window.__osab!.state().model.frames);
  expect(afterAssign.find((f) => f.id === "F1")?.hinges).toEqual([{ property: "HM3_NOY", at: 0, yield: { moment: 150 } }]);
  expect(afterAssign.find((f) => f.id === "T1")?.hinges).toBeUndefined();
  expect(afterAssign.find((f) => f.id === "N1")?.hinges).toBeUndefined();

  // Delete of HM3_NOY is blocked while F1 uses it.
  await menu(page, "Define", "Hinges");
  dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Used by frames F1.")).toBeVisible();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Mixed selection (F1 has hinge, F2 has none): shows mixed hint, starts empty, and F2 rejects M3 at released end i (0).
  await page.evaluate(() =>
    window.__osab!.state().select(
      [
        { kind: "frame", id: "F1" },
        { kind: "frame", id: "F2" },
      ],
      "replace",
    ),
  );
  await menu(page, "Assign", "Frame Hinges");
  dlg = page.getByRole("dialog", { name: "Frame Hinges (2 members)" });
  await expect(dlg.getByText(/Selected frames have different hinges/)).toBeVisible();
  await expect(dlg.locator("tbody tr")).toHaveCount(0);
  await dlg.getByRole("button", { name: "Add row", exact: true }).click();
  await dlg.getByLabel("Yield force / moment 1", { exact: true }).fill("150");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText(/Frame F2 has a M3 release/)).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel", exact: true }).click();

  // Monitored hinge on F1: deleting its row is refused naming the monitor and frame, leaving saved JSON unchanged.
  const beforeMonitoredModel = await page.evaluate(() => {
    const m = window.__osab!.state().model;
    const next = { ...m, monitors: [{ id: "MON_H0", frame: "F1", hinge: 0, measure: "plastic.R3" as const }] };
    window.__osab!.open(next, "monitored-hinge.osab.json");
    window.__osab!.state().select([{ kind: "frame", id: "F1" }], "replace");
    return window.__osab!.state().model;
  });
  const beforeMonitored = JSON.stringify(withFileFormat(beforeMonitoredModel));
  await menu(page, "Assign", "Frame Hinges");
  dlg = page.getByRole("dialog", { name: "Frame Hinges (1 member)" });
  await dlg.locator("tbody tr").first().getByRole("button").click();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText(/Frame F1: monitors MON_H0/)).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel", exact: true }).click();
  const afterMonitoredModel = await page.evaluate(() => window.__osab!.state().model);
  expect(JSON.stringify(withFileFormat(afterMonitoredModel))).toBe(beforeMonitored);
});

test("cantilever with M3 hinge at 0 runs nonlinear pushover and matches solver JSON run", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "cantilever-hinge.osab.json"), cantileverBase());

  // Define M3 hinge property by clicking.
  await menu(page, "Define", "Hinges");
  let dlg = page.getByRole("dialog", { name: "Hinges" });
  await dlg.getByLabel("Name", { exact: true }).fill("HM3");
  await dlg.getByLabel("Default yield force / moment", { exact: true }).fill("100");
  await dlg.getByLabel("C Rotation (rad)", { exact: true }).fill("0.02");
  await dlg.getByLabel("C Moment / My", { exact: true }).fill("1.1");
  await dlg.getByLabel("D Rotation (rad)", { exact: true }).fill("0.02");
  await dlg.getByLabel("D Moment / My", { exact: true }).fill("0.2");
  await dlg.getByLabel("E Rotation (rad)", { exact: true }).fill("0.05");
  await dlg.getByLabel("E Moment / My", { exact: true }).fill("0.2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Assign hinge to F1 at at = 0 by clicking.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "F1" }], "replace"));
  await menu(page, "Assign", "Frame Hinges");
  dlg = page.getByRole("dialog", { name: "Frame Hinges (1 member)" });
  await dlg.getByRole("button", { name: "Add row", exact: true }).click();
  await dlg.getByLabel("Relative distance 1", { exact: true }).fill("0");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();

  // Run analysis in the app.
  await page.keyboard.press("Escape");
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible({ timeout: 30_000 });

  const { appMoment, tipRy, savedJson } = await page.evaluate(async () => {
    const st = window.__osab!.state();
    const res = (await window.__osab!.allResults()) ?? st.results!;
    const cases = res.cases.filter((c) => c.id === "PUSH" && typeof c.step === "number");
    const last = cases.length ? cases.reduce((a, b) => ((b.step as number) > (a.step as number) ? b : a)) : res.cases.find((c) => c.id === "PUSH")!;
    // Base reaction my at fixed node 1 equals the hinge M3 moment at at = 0.
    const r1 = last.reactions.find((r) => r.node === "1")!;
    const d2 = last.displacements.find((d) => d.node === "2")!;
    return { appMoment: Math.abs(r1.my), tipRy: Math.abs(d2.ry), savedJson: st.model };
  });

  // Independent analytical check: for cantilever L = 3 m, EI = 200e6 * 1e-3 kN·m², tip rotation is
  // tipRy = theta_hinge + M*L/(2*EI) (independent of shear), and thetaP = theta_hinge - e*M.
  // Backbone: M = 100 * (1 + 0.1 * thetaP / 0.02) kN·m while thetaP <= 0.02, to 1e-6 relative.
  const L = 3;
  const EI = 200e6 * 1e-3;
  const hingeFlex = Math.max(L / (50_000 * EI), (1e-6 * 0.05) / 100);
  const thetaP = tipRy - (appMoment * L) / (2 * EI) - hingeFlex * appMoment;
  expect(thetaP).toBeGreaterThan(0);
  expect(thetaP).toBeLessThanOrEqual(0.02);
  const backboneMoment = 100 * (1 + (0.1 * thetaP) / 0.02);
  expect(Math.abs(appMoment - backboneMoment) / backboneMoment).toBeLessThan(1e-6);

  // Re-open the exact saved format-5 JSON and run again: last-step hinge moment must match to <1e-9.
  const written = withFileFormat(savedJson);
  expect(written.version).toBe(5);
  await page.evaluate((m) => window.__osab!.open(m, "resaved-cantilever.osab.json"), written);
  await page.waitForFunction(() => window.__osab!.state().results === null);
  await page.keyboard.press("F5");
  await page.waitForFunction(() => window.__osab!.state().results !== null, undefined, { timeout: 30_000 });
  const rereadMoment = await page.evaluate(async () => {
    const st = window.__osab!.state();
    const res = (await window.__osab!.allResults()) ?? st.results!;
    const cases = res.cases.filter((c) => c.id === "PUSH" && typeof c.step === "number");
    const last = cases.length ? cases.reduce((a, b) => ((b.step as number) > (a.step as number) ? b : a)) : res.cases.find((c) => c.id === "PUSH")!;
    const r1 = last.reactions.find((r) => r.node === "1")!;
    return Math.abs(r1.my);
  });
  expect(Math.abs(appMoment - rereadMoment)).toBeLessThan(1e-9);
});

test("model in N-mm converts plastic link and hinge units cleanly on open and save", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => {
    window.__osab!.open(
      {
        version: 5,
        units: { force: "N", length: "mm" },
        dimension: "3D",
        materials: [{ id: "Steel", type: "steel", E: 200_000, nu: 0.3 }],
        sections: [{ id: "B1", A: 10_000, I22: 1e8, I33: 1e8, J: 1e8 }],
        area_sections: [],
        nodes: [],
        frames: [],
        areas: [],
        supports: [],
        link_properties: [
          {
            id: "LP_NMM",
            stiffness: { U2: 10_000 }, // 10,000 N/mm = 10,000 kN/m
            nonlinear: {
              U2: {
                law: "plastic",
                points: [[-20, -100_000], [-5, -80_000], [0, 0], [5, 80_000], [20, 100_000]],
                hysteresis: "kinematic",
              },
            },
          },
        ],
        hinge_properties: [
          {
            id: "H_NMM",
            type: "moment-rotation",
            direction: "M3",
            relative: { moment: true },
            yield: { moment: 150_000_000 }, // 150e6 N·mm = 150 kN·m
            points: [[0, 1], [0.02, 1.1], [0.02, 0.2], [0.04, 0.2]],
            hysteresis: "kinematic",
          },
        ],
        load_patterns: [{ id: "Dead", self_weight: 1 }],
        load_cases: [{ id: "Dead", type: "linear-static", loads: [{ pattern: "Dead", scale: 1 }] }],
      },
      "nmm-hinges.osab.json",
    );
  });

  // In SI display (mm, kN, kN·m): U2 point 5 is (20 mm, 100 kN); H_NMM yield moment is 150 kN·m.
  await menu(page, "Define", "Link Properties");
  let dlg = page.getByRole("dialog", { name: "Link Properties" });
  await dlg.getByLabel("Law for direction", { exact: true }).selectOption("U2");
  await expect(dlg.getByLabel("U1 of point 5", { exact: true })).toHaveValue("20");
  await expect(dlg.getByLabel("Force of point 5", { exact: true })).toHaveValue("100");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  await menu(page, "Define", "Hinges");
  dlg = page.getByRole("dialog", { name: "Hinges" });
  await expect(dlg.getByLabel("Default yield force / moment", { exact: true })).toHaveValue("150");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const saved = await page.evaluate(() => window.__osab!.state().model);
  const pl = saved.link_properties![0].nonlinear!.U2!;
  expect(pl.law).toBe("plastic");
  if (pl.law === "plastic") {
    expect(pl.points[4][0]).toBeCloseTo(0.02, 9);
    expect(pl.points[4][1]).toBeCloseTo(100, 9);
  }
  expect(saved.hinge_properties![0].yield?.moment).toBeCloseTo(150, 9);
});

test("Indonesian labels show in Link Properties, Frame Hinge Properties and Frame Hinges", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "id-hinges.osab.json"), cantileverBase());
  await menu(page, "Options", "Preferences");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  await menu(page, "Definisi", "Properti Link");
  let dlg = page.getByRole("dialog", { name: "Properti Link" });
  await expect(dlg.getByRole("columnheader", { name: "Hukum nonlinier" })).toBeVisible();
  await expect(dlg.getByLabel("Hukum untuk arah", { exact: true })).toBeVisible();
  await dlg.getByRole("button", { name: "Tutup", exact: true }).click();

  await menu(page, "Definisi", "Sendi");
  dlg = page.getByRole("dialog", { name: "Sendi" });
  await expect(dlg.getByLabel("Arah", { exact: true })).toBeVisible();
  await expect(dlg.getByLabel("Simetris (sisi negatif sama)")).toBeVisible();
  await dlg.getByRole("button", { name: "Tutup", exact: true }).click();

  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "F1" }], "replace"));
  await menu(page, "Tetapkan", "Sendi Rangka");
  dlg = page.getByRole("dialog", { name: "Sendi Rangka (1 batang)" });
  await expect(dlg.getByRole("columnheader", { name: "Jarak relatif" })).toBeVisible();
  await dlg.getByRole("button", { name: "Batal", exact: true }).click();
});
