// Phase 2b acceptance: model and solve B15 (a portal frame on spring bases with rigid end zones) only by
// clicking, then compare with its hand and reference values (tests/benchmarks/b15_...).

import { expect, test } from "@playwright/test";

import { bench as benchFile, clickAt, compareResults, expandTree, fill, labelIds, menu, addPattern, noSelfWeight, chooseTables, openApp, elevation, newModelSteps } from "./helpers";

const bench = (f: string) => benchFile("b15_portal_springs_rigid_zones", f);

test("spring-supported frame with rigid links B15 by clicking matches the reference values", async ({ page }) => {
  await openApp(page);

  // Grid lines at the column lines (0, 6) and at the beam ends (0.2, 5.8); one 4 m story.
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "0.2, 5.6, 0.2");
  await fill(page, "Y grid spacings", "");
  await fill(page, "Story heights", "4");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await noSelfWeight(page);
  await elevation(page, "X-Z");
  await menu(page, "Analyze", "Analysis Options");
  await page.getByRole("dialog").getByLabel(/Plane frame in X-Z/).check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();

  // Sections COL and BEAM, load case WIND (as in B05).
  await menu(page, "Define", "Frame Sections");
  const addSection = async (name: string, props: Record<string, string>) => {
    await page.getByRole("dialog").getByRole("button", { name: "Add New…" }).click();
    await fill(page, "Name", name);
    await page.getByRole("dialog").getByLabel("Section shape").selectOption("general");
    for (const [k, v] of Object.entries(props)) await fill(page, k, v);
    await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
  };
  await addSection("COL", { "Area A": "120", "I33 (about local 3, major)": "15000", "I22 (about local 2, minor)": "5000", "Torsion constant J": "200" });
  await addSection("BEAM", { "Area A": "80", "I33 (about local 3, major)": "25000", "I22 (about local 2, minor)": "4000", "Torsion constant J": "100" });
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  await addPattern(page, "WIND", "Wind");

  // Columns, then the beam between the end-zone grid lines.
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("COL");
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [0, 0, 4]);
  await page.keyboard.press("Enter");
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [6, 0, 0]);
  await page.keyboard.press("Enter");
  await page.getByLabel("Draw section").selectOption("BEAM");
  await clickAt(page, [0.2, 0, 4]);
  await clickAt(page, [5.8, 0, 4]);
  await page.keyboard.press("Escape");

  // Rigid end zones: Draw > Rigid Link from each column top to the beam end (the right one drawn
  // column-first on purpose: the end-order rule still makes the beam end end i).
  await page.getByRole("button", { name: "═ Link" }).click();
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [0.2, 0, 4]);
  await page.keyboard.press("Enter");
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [5.8, 0, 4]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  // Bases: UZ restrained (Roller), springs in UX and RY.
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [6, 0, 0]);
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Roller" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await menu(page, "Assign", "Joint Springs");
  await fill(page, "UX", "30000");
  await fill(page, "RY", "25000");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // DEAD: 15 kN/m gravity on the beam. WIND: 5 kN at each column top.
  await clickAt(page, [3, 0, 4]);
  await menu(page, "Assign", "Frame Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("DEAD");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load w", "15");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 4]);
  await menu(page, "Assign", "Joint Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("WIND");
  await fill(page, "FX", "5");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // The model is B15: same joints, members, links, supports, springs and loads (joints drawn here are 1, 2…; the benchmark names frames and links like their labels).
  const J = (id: string) => id;
  const raw = bench("model.json");
  const withNode = <T extends { node: string }>(list: T[]) => list.map((x) => ({ ...x, node: J(x.node) }));
  const b15 = {
    ...raw,
    nodes: raw.nodes.map((n: { id: string }) => ({ ...n, id: J(n.id) })),
    frames: raw.frames.map((e: { nodes: string[] }) => ({ ...e, nodes: e.nodes.map(J) })),
    links: raw.links.map((l: { nodes: string[] }) => ({ ...l, nodes: l.nodes.map(J) })),
    supports: withNode(raw.supports),
    springs: withNode(raw.springs),
    load_cases: raw.load_cases.map((c: { node_loads?: { node: string }[] }) => (c.node_loads ? { ...c, node_loads: withNode(c.node_loads) } : c)),
  };
  const m = await page.evaluate(() => window.__osab!.state().model);
  const xyz = (list: { id: string; x: number; y: number; z: number }[]) => list.map((n) => [n.id, n.x, n.y, n.z]);
  expect(xyz(m.nodes)).toEqual(xyz(b15.nodes));
  expect(m.frames.map((e) => [e.label, e.section, ...e.nodes])).toEqual(
    b15.frames.map((e: { id: string; section: string; nodes: string[] }) => [e.id, e.section, ...e.nodes]),
  );
  expect(m.links.map(({ id: _, label, ...l }) => ({ id: label, ...l }))).toEqual(b15.links);
  expect(m.supports).toEqual(b15.supports);
  expect(m.springs).toEqual(b15.springs);
  const labelOf = new Map(m.frames.map((f) => [f.id, f.label]));
  const byLabel = (p: (typeof m.load_patterns)[number]) => ({ ...p, frame_loads: p.frame_loads.map((l) => ({ ...l, frame: labelOf.get(l.frame)! })) });
  expect(m.load_patterns.map(({ type: _, ...p }) => byLabel(p as (typeof m.load_patterns)[number]))).toEqual(b15.load_cases.map((c: object) => ({ node_loads: [], frame_loads: [], area_loads: [], ...c })));

  // Run (F5): every hand and reference value within 0.1% (link forces against the hand values).
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.");
  expect(await compareResults(page, bench("hand.json").values, labelIds(m, J))).toBe(9);

  // Results on screen: link force diagram in the member panel, springs in the reactions table.
  await page.keyboard.press("F7");
  await clickAt(page, [0.1, 0, 4]);
  await expect(page.getByTestId("member-panel")).toContainText("K1 — DEAD");
  await page.screenshot({ path: "test-results/b15-forces.png" });
  await page.keyboard.press("F4");
  await page.screenshot({ path: "test-results/b15-model.png" });
  await page.keyboard.press("Control+t");
  await chooseTables(page, ["Joint Reactions", "Link Forces"]);
  await expect(page.getByRole("dialog")).toContainText("Includes spring forces");
  await page.getByRole("dialog").getByRole("button", { name: "Link Forces" }).click();
  await expect(page.getByTestId("table-linkForces")).toContainText("K2");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // Model Explorer counts the links and springs.
  const tree = page.getByRole("tree", { name: "Model explorer" });
  await expandTree(page);
  await expect(tree.getByRole("treeitem", { name: "Links", exact: true })).toContainText("Links (2)");
  await expect(tree.getByRole("treeitem", { name: "Springs", exact: true })).toContainText("Springs (2)");
  await tree.getByRole("treeitem", { name: "Links", exact: true }).dblclick();
  expect((await page.evaluate(() => window.__osab!.state().selection)).links.sort()).toEqual(["K1", "K2"]);
});
