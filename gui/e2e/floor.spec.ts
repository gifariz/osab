// Phase 3b acceptance: model B42 only by clicking (grid, columns, beams, ONE L-shaped floor polygon, an
// opening, the Rectangular mesh setting), with the defaults of drawn objects (automatic end offsets: that is
// B76, the L-shaped floor example), run it and compare every reference value
// (tests/benchmarks/b76_l_floor_offsets): joint and mesh-joint displacements, reactions, the shell forces of
// every mesh element and the frame end forces. Joints, mesh elements and frames are matched to the
// benchmark's by coordinates (the app numbers what it draws in its own order).

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { expect, test, type Page } from "@playwright/test";

import type { MeshView } from "../src/ipc/backend";
import { WasmSolver } from "../src/ipc/wasm";
import { bench as benchFile, clickAt, fill, menu, addPattern, noSelfWeight, openApp, elevation, newModelSteps, comparePublic } from "./helpers";

const NAME = "b76_l_floor_offsets";
const shots = process.env.OSAB_SHOTS;

type Node = { id: string; x?: number; y?: number; z?: number };
const key = (p: { x?: number; y?: number; z?: number }) => [p.x ?? 0, p.y ?? 0, p.z ?? 0].map((v) => v.toFixed(4)).join(",");
const setKey = (keys: string[]) => [...keys].sort().join("|");

/** The benchmark's analysis model (its joints, mesh joints and mesh elements), from the mesh step (the
 * WebAssembly solver that `npm run dev:web` builds). */
async function benchAnalysis() {
  const solver = await WasmSolver.load(readFileSync(fileURLToPath(new URL("../src/ipc/osab.wasm", import.meta.url))));
  const ref = benchFile(NAME, "model.json");
  const { mesh } = solver.call<MeshView>("mesh", ref).ok!;
  return { nodes: [...ref.nodes, ...mesh.joints] as Node[], areas: mesh.shells.map((e) => ({ id: e.id, nodes: e.nodes })) };
}

async function addSection(page: Page, name: string, depth: string, width: string) {
  await page.getByRole("dialog").getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", name);
  await page.getByRole("dialog").getByLabel("Section shape").selectOption("rectangle");
  await fill(page, "Depth (local 2)", depth);
  await fill(page, "Width (local 3)", width);
  await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
}

test("L-shaped floor with an opening on beams and columns (B76) by clicking matches the reference values", async ({ page }) => {
  await openApp(page);

  // Grid: 2 x 4 m bays both ways, one 3 m story.
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "2*4");
  await fill(page, "Y grid spacings", "2*4");
  await fill(page, "Story heights", "3");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await noSelfWeight(page);

  // Sections: columns 0.4 x 0.4, beams 0.3 wide and 0.5 deep (the new model has Concrete and Slab1).
  await menu(page, "Define", "Frame Sections");
  await addSection(page, "COL", "400", "400"); // section sizes in mm (SI display units)
  await addSection(page, "BEAM", "500", "300");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  // A second load pattern (and its case).
  await addPattern(page, "LIVE", "Live");

  // Columns in the elevations Y = 0, 4 and 8 (none at x = 8, y = 8: that corner is cut out of the L).
  await elevation(page, "X-Z");
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("COL");
  await page.getByLabel("Draw material").selectOption("Concrete");
  for (const [y, xs] of [[0, [0, 4, 8]], [4, [0, 4, 8]], [8, [0, 4]]] as [number, number[]][]) {
    for (const x of xs) {
      await clickAt(page, [x, y, 0]);
      await clickAt(page, [x, y, 3]);
      await page.keyboard.press("Enter");
    }
    await page.keyboard.press("PageUp");
  }
  await page.keyboard.press("Escape");

  // Beams in the plan at the story: round the L, then the two inner lines.
  await page.getByRole("button", { name: "Plan" }).click();
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("BEAM");
  const chain = async (pts: [number, number][]) => {
    for (const [x, y] of pts) await clickAt(page, [x, y, 3]);
    await page.keyboard.press("Enter");
  };
  await chain([[0, 0], [4, 0], [8, 0], [8, 4], [4, 4], [4, 8], [0, 8], [0, 4], [0, 0]]);
  await chain([[4, 0], [4, 4]]);
  await chain([[0, 4], [4, 4]]);
  await page.keyboard.press("Escape");

  // The floor: ONE area with six corners, closed by clicking its first corner again.
  await page.getByRole("button", { name: "▱ Area" }).click();
  await expect(page.getByLabel("Draw area section")).toHaveValue("Slab1");
  const L: [number, number][] = [[0, 0], [8, 0], [8, 4], [4, 4], [4, 8], [0, 8]];
  for (const [x, y] of [...L, L[0]]) await clickAt(page, [x, y, 3]);
  await page.keyboard.press("Escape");

  // The opening's corners off the grid, typed exactly (Draw > Joint by Coordinates), then clicked.
  await menu(page, "Draw", "Joint by Coordinates");
  const hole: [number, number][] = [[1, 5], [2, 5], [2, 7], [1, 7]];
  for (const [x, y] of hole) {
    await fill(page, "X", String(x));
    await fill(page, "Y", String(y));
    await fill(page, "Z", "3");
    await page.getByRole("dialog").getByRole("button", { name: "Add Joint" }).click();
  }
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  // Draw Area with the section list on Opening.
  await page.getByRole("button", { name: "▱ Area" }).click();
  await page.getByLabel("Draw area section").selectOption({ label: "Opening" });
  for (const [x, y] of hole) await clickAt(page, [x, y, 3]);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.areas.map((a) => [a.id, a.nodes.length, !!a.opening])).toEqual([
    ["A1", 6, false],
    ["A2", 4, true],
  ]);

  // Mesh: Rectangular, 1 m (the reference's floor auto mesh options).
  await menu(page, "Analyze", "Mesh Settings");
  await page.getByRole("dialog").getByLabel("Floor mesh").selectOption("rectangular");
  await fill(page, "Maximum size, floors", "1");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  // Loads: 6 kN/m² on the floor (DEAD), 10 kN/m on the beam from (0, 0) to (4, 0) (LIVE).
  await clickAt(page, [6, 2, 3]);
  await menu(page, "Assign", "Area Loads");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load q", "6");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");
  await clickAt(page, [2, 0, 3]);
  await menu(page, "Assign", "Frame Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("LIVE");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load w", "10");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // Fixed column bases: the plan at Base, select all, Assign > Joint Restraints.
  await page.keyboard.press("PageDown");
  await page.keyboard.press("Control+a");
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Fixed" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // The same objects as the benchmark (by coordinates): 8 columns, 10 beams, the floor and the opening.
  m = await page.evaluate(() => window.__osab!.state().model);
  const ref = benchFile(NAME, "model.json");
  expect(m.frames).toHaveLength(ref.frames.length);
  expect(m.supports).toHaveLength(ref.supports.length);
  expect(m.mesh).toEqual(ref.mesh);
  if (shots) await page.screenshot({ path: `${shots}/b42-plan.png` });

  // Run.
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  const r = (await page.evaluate(() => window.__osab!.allResults()))!;

  // Joints and mesh joints, mesh elements and frames of the benchmark -> the app's, by coordinates.
  const an = await benchAnalysis();
  const appAt = new Map<string, string>();
  for (const n of m.nodes) appAt.set(key(n), n.id);
  for (const j of r.mesh!.joints) appAt.set(key(j), j.id);
  const refAt = new Map(an.nodes.map((n) => [n.id, key(n)]));
  const node = (id: string) => appAt.get(refAt.get(id)!)!;
  const appCorners = (nodes: string[], at: Map<string, string>) => setKey(nodes.map((n) => at.get(n)!));
  const appKeyOf = new Map<string, string>([...m.nodes.map((n) => [n.id, key(n)] as const), ...r.mesh!.joints.map((j) => [j.id, key(j)] as const)]);
  const appElement = new Map(r.mesh!.shells.map((e) => [appCorners(e.nodes, appKeyOf), e.id]));
  const shell = (id: string) => appElement.get(appCorners(an.areas.find((a) => a.id === id)!.nodes, refAt))!;
  const refNodeKey = new Map((ref.nodes as Node[]).map((n) => [n.id, key(n)]));
  const appFrame = new Map(m.frames.map((f) => [setKey(f.nodes.map((n) => appKeyOf.get(n)!)), f.id]));
  const element = (id: string) => appFrame.get(setKey(ref.frames.find((f: { id: string }) => f.id === id).nodes.map((n: string) => refNodeKey.get(n)!)))!;

  expect(await comparePublic(page, NAME, { node, element, shell })).toBeGreaterThan(0);
  if (shots) {
    await menu(page, "Display", "Shell Forces");
    await page.getByRole("button", { name: "3D" }).click();
    await page.screenshot({ path: `${shots}/b42-m11.png` });
  }
});
