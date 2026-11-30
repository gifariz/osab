// Phase 3a acceptance: model and solve B24 (a Shell-Thin slab on four columns) only by clicking, then
// compare with its reference values (tests/benchmarks/b24_slab_on_columns/): joint displacements,
// reactions, column forces and the shell corner forces of all 16 areas.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, clickAt, fill, labelIds, menu, noSelfWeight, chooseTables, openApp, elevation, newModelSteps, comparePublic } from "./helpers";

const bench = (f: string) => benchFile("b24_slab_on_columns", f);
const shots = process.env.OSAB_SHOTS;

async function shot(page: Page, name: string) {
  if (shots) await page.screenshot({ path: `${shots}/${name}.png` });
}

test("slab on columns B24 by clicking matches the reference values", async ({ page }) => {
  await openApp(page);

  // A 4 x 4 grid of 1.5 m bays and one 3.5 m story.
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "4*1.5");
  await fill(page, "Y grid spacings", "4*1.5");
  await fill(page, "Story heights", "3.5");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await noSelfWeight(page);

  // Column section COL: a 0.4 x 0.4 rectangle (the new model already has concrete and Slab1).
  await menu(page, "Define", "Frame Sections");
  await page.getByRole("dialog").getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "COL");
  await page.getByRole("dialog").getByLabel("Section shape").selectOption("rectangle");
  await fill(page, "Depth (local 2)", "400"); // mm (SI display units)
  await fill(page, "Width (local 3)", "400");
  await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // Columns in the elevations at Y = 0 and Y = 6, labelled C1..C4 like the benchmark.
  await elevation(page, "X-Z");
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("COL");
  await page.getByLabel("Draw material").selectOption("Concrete");
  const column = async (x: number, y: number) => {
    await clickAt(page, [x, y, 0]);
    await clickAt(page, [x, y, 3.5]);
    await page.keyboard.press("Enter");
  };
  await column(0, 0);
  await column(6, 0);
  for (let i = 0; i < 4; i++) await page.keyboard.press("PageUp");
  await column(6, 6);
  await column(0, 6);
  await page.keyboard.press("Escape");

  // The slab: Draw Area in the plan at the story, four corners and Enter per bay (A1..A16, row by row).
  await page.getByRole("button", { name: "Plan" }).click();
  await page.getByRole("button", { name: "▱ Area" }).click();
  await expect(page.getByLabel("Draw area section")).toHaveValue("Slab1");
  for (let j = 0; j < 4; j++)
    for (let i = 0; i < 4; i++) {
      const [x, y] = [i * 1.5, j * 1.5];
      for (const p of [[x, y], [x + 1.5, y], [x + 1.5, y + 1.5], [x, y + 1.5]]) await clickAt(page, [p[0], p[1], 3.5]);
      await page.keyboard.press("Enter");
    }
  await page.keyboard.press("Escape");
  expect(await page.evaluate(() => window.__osab!.state().model.areas.map((a) => [a.id, a.label]))).toEqual(Array.from({ length: 16 }, (_, k) => [`A${k + 1}`, `F${k + 1}`]));

  // 8 kN/m² gravity on every area: select all in the plan, Assign > Area Loads.
  await page.keyboard.press("Control+a");
  await menu(page, "Assign", "Area Loads");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load q", "8");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await shot(page, "b24-plan-loads");

  // The reference was run with No Auto Mesh: one element per area (Assign > Area Mesh Options, the
  // areas still selected).
  await menu(page, "Assign", "Area Mesh Options");
  await page.getByRole("dialog").getByLabel(/No mesh/).check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await page.evaluate(() => window.__osab!.state().model.areas)).every((a) => a.mesh === "none")).toBe(true);

  // Fixed column bases: the plan at Base, select all, Assign > Joint Restraints.
  await page.keyboard.press("Escape");
  await page.keyboard.press("PageDown");
  await page.keyboard.press("Control+a");
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Fixed" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // The model matches the benchmark's.
  const ref = bench("model.json");
  const m = await page.evaluate(() => window.__osab!.state().model);
  const at = (p: { x: number; y: number; z: number }) => `${p.x},${p.y},${p.z}`;
  const appNode = new Map(m.nodes.map((n) => [at(n), n.id]));
  const nodeId = new Map<string, string>(ref.nodes.map((n: { id: string; x: number; y: number; z: number }) => [n.id, appNode.get(at(n))!]));
  expect(m.nodes).toHaveLength(ref.nodes.length);
  const corners = (nodes: string[]) => nodes.map((n) => m.nodes.find((x) => x.id === n)).map((n) => at(n!));
  for (const a of ref.areas as { id: string; nodes: string[] }[]) {
    const mine = m.areas.find((x) => x.label === a.id)!;
    expect(corners(mine.nodes), a.id).toEqual(a.nodes.map((n) => at(ref.nodes.find((x: { id: string }) => x.id === n))));
  }
  const areaId = labelIds(m).area!;
  expect(m.load_patterns[0].area_loads).toEqual(ref.load_cases[0].area_loads.map((l: { area: string }) => ({ ...l, area: areaId(l.area) })));
  expect(m.frames.map((e) => [e.label, ...corners(e.nodes)])).toEqual(
    ref.frames.map((e: { id: string; nodes: string[] }) => [e.id, ...e.nodes.map((n) => at(ref.nodes.find((x: { id: string }) => x.id === n)))]),
  );

  // Run and compare everything the reference reports for this model.
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b24_slab_on_columns", labelIds(m, (id) => nodeId.get(id)!))).toBeGreaterThan(0);

  // Shell force contours, the deformed shape and the extruded view draw without errors.
  await menu(page, "Display", "Shell Forces");
  await page.getByRole("button", { name: "3D" }).click();
  await expect(page.getByTestId("contour-legend")).toBeVisible();
  await shot(page, "b24-m11");
  await page.getByLabel("Shell force component").selectOption("MMAX");
  await page.getByText("Averaged at joints").click();
  await shot(page, "b24-mmax-averaged");
  await menu(page, "Display", "Deformed Shape");
  await shot(page, "b24-deformed");
  // Hovering the deformed shape snaps to a joint (mesh joints too) and shows its six displacements next to it (plan view:
  // the vertical deflection does not move the joint on screen).
  await page.getByRole("button", { name: "Plan" }).click();
  const hovered = await page.evaluate(() => {
    const s = window.__osab!.state();
    // B24 here is analysed unmeshed: an object joint (mesh joints are snapped to the same way).
    const j = s.model.nodes.find((x) => Math.abs(x.z - s.view.at) < 1e-6)!;
    return { id: j.id, p: window.__osab!.project([j.x, j.y, j.z]) };
  });
  const box = (await page.getByTestId("viewport").boundingBox())!;
  await page.mouse.move(box.x + hovered.p!.x + 3, box.y + hovered.p!.y + 2);
  const label = page.getByTestId("joint-values");
  await expect(label).toContainText(`Joint ${hovered.id}`);
  for (const k of ["UX", "UY", "UZ", "RX", "RY", "RZ"]) await expect(label).toContainText(k);
  // The status bar gives the joint's own coordinates, not where the deformed shape draws it.
  const own = await page.evaluate((id) => window.__osab!.state().model.nodes.find((n) => n.id === id)!, hovered.id);
  await expect(page.locator(".coords")).toContainText(`Z ${own.z} m`);
  await shot(page, "b24-deformed-hover");
  await menu(page, "Display", "Undeformed Shape");
  await page.getByRole("button", { name: "▣ Extrude" }).click();
  await shot(page, "b24-extrude");

  // Area forces table.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Area Forces"]);
  await expect(page.getByTestId("table-areaForces").locator("tbody tr")).toHaveCount(64);
});

test("draw a wall by its corners, divide it and assign its section and local axes", async ({ page }) => {
  await openApp(page);
  await elevation(page, "X-Z");
  await page.getByRole("button", { name: "▱ Area" }).click();
  await page.getByLabel("Draw area section").selectOption("Wall1");
  // Corners clicked from the top: the wall is stored from its first lowest corner, like the reference.
  for (const p of [[0, 0, 4], [6, 0, 4], [6, 0, 0], [0, 0, 0]] as [number, number, number][]) await clickAt(page, p);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas).toEqual([{ id: "A1", label: "W1", nodes: ["3", "4", "1", "2"], section: "Wall1" }]);

  // Select it by clicking inside, divide 2 x 2, then rotate the local axes of the pieces.
  await clickAt(page, [3, 0, 2]);
  await menu(page, "Edit", "Divide Areas");
  await page.getByRole("dialog").getByLabel("Divide quadrilaterals and triangles into").check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas.map((a) => a.id)).toEqual(["A2", "A3", "A4", "A5"]);
  expect(m.nodes).toHaveLength(9);
  await expect(page.locator(".statusbar")).toContainText("4 areas");
  await menu(page, "Assign", "Area Section / Local Axes");
  await page.getByRole("dialog").getByLabel("Area section").selectOption("Slab1");
  await fill(page, "Local axis angle", "90");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas.every((a) => a.section === "Slab1" && a.angle === 90)).toBe(true);

  // Undo puts the single wall back.
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas.map((a) => a.id)).toEqual(["A1"]);
});

test("draw triangular areas (Enter after three corners) and divide one", async ({ page }) => {
  await openApp(page);
  await page.getByRole("button", { name: "Plan" }).click();
  await page.getByRole("button", { name: "▱ Area" }).click();
  // Plan at the top story (z = 4): two triangles that make up the 6 x 6 bay.
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [6, 6, 4]);
  await page.keyboard.press("Enter");
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 6, 4]);
  await clickAt(page, [0, 6, 4]);
  await page.keyboard.press("Enter");
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas.map((a) => [a.id, a.nodes.length])).toEqual([
    ["A1", 3],
    ["A2", 3],
  ]);
  expect(m.nodes).toHaveLength(4);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/triangles.png` });

  await page.keyboard.press("Escape");
  await clickAt(page, [4, 2, 4]);
  await menu(page, "Edit", "Divide Areas");
  await page.getByRole("dialog").getByLabel("Divide quadrilaterals and triangles into").check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas).toHaveLength(5);
  expect(m.areas.every((a) => a.nodes.length === 3)).toBe(true);
});

test("Divide Areas cuts a floor at a selected beam; Merge Floor Areas joins the pieces again", async ({ page }) => {
  await openApp(page);
  // A 12 x 6 floor at z = 4 with a beam across it at x = 6 (the new model's materials and sections).
  await page.evaluate(() => {
    const base = window.__osab!.state().model;
    const n = (id: string, x: number, y: number) => ({ id, x, y, z: 4 });
    window.__osab!.open(
      {
        ...base,
        nodes: [n("1", 0, 0), n("2", 12, 0), n("3", 12, 6), n("4", 0, 6), n("5", 6, 0), n("6", 6, 6)],
        frames: [{ id: "M1", type: "frame", nodes: ["5", "6"], material: "Concrete", section: "FSEC1" }],
        areas: [{ id: "A1", nodes: ["1", "2", "3", "4"], section: "Slab1" }],
        supports: [],
      },
      "cut.json",
    );
  });
  let m = await page.evaluate(() => window.__osab!.state().model);
  const floorId = m.areas[0].id;
  const beam = m.frames[0];
  await page.getByRole("button", { name: "⬚ Select" }).click();
  await page.evaluate(
    ([a, f]) => window.__osab!.state().select([{ kind: "area", id: a }, { kind: "frame", id: f }], "replace"),
    [floorId, beam.id] as const,
  );
  await menu(page, "Edit", "Divide Areas");
  const dlg = page.getByRole("dialog");
  await expect(dlg.getByLabel("Cut floors at the selected frames")).toBeChecked();
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas).toHaveLength(2);
  const pieces = m.areas.map((a) => a.id);
  await page.evaluate((ids) => window.__osab!.state().select(ids.map((id) => ({ kind: "area" as const, id })), "replace"), pieces);
  await menu(page, "Edit", "Merge Floor Areas");
  const mg = page.getByRole("dialog", { name: "Merge Floor Areas" });
  await expect(mg.getByRole("img", { name: "Plan of the floors" })).toBeVisible();
  await expect(mg.getByText("Merged area 1")).toBeVisible();
  await mg.getByRole("button", { name: "OK", exact: true }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas).toHaveLength(1);
  // The two cut joints stay (on the outline, where the beam meets it).
  expect(m.areas[0].nodes).toHaveLength(6);
});
