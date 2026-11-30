// Edit > Divide Frames: into n frames, at crossings and selected joints, at the visible grid lines; loads follow
// the pieces; Undo puts the frame back.

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

/** Opens a model on the new model's grid (x lines at 0, 6, 12) with these joints and frames at z = 4. */
async function openFrames(page: Page, nodes: [string, number, number][], frames: [string, string, string][]) {
  await page.evaluate(
    ([ns, fs]) => {
      const base = window.__osab!.state().model;
      window.__osab!.open(
        {
          ...base,
          nodes: ns.map(([id, x, y]) => ({ id, x, y, z: 4 })),
          frames: fs.map(([id, a, b]) => ({ id, type: "frame" as const, nodes: [a, b] as [string, string], material: "Concrete", section: "FSEC1" })),
          areas: [],
          supports: [],
          load_patterns: base.load_patterns.map((p) =>
            p.id === "Dead" ? { ...p, frame_loads: fs.map(([id]) => ({ type: "uniform" as const, frame: id, dir: "Z" as const, w: -5 })) } : p,
          ),
        },
        "frames.json",
      );
    },
    [nodes, frames] as const,
  );
}

const model = (page: Page) => page.evaluate(() => window.__osab!.state().model);
const selectFrames = (page: Page, ids: string[]) =>
  page.evaluate((list) => window.__osab!.state().select(list.map((id) => ({ kind: "frame" as const, id })), "replace"), ids);

test("Divide Frames into 3: pieces with the loads, selected; Undo puts the frame back", async ({ page }) => {
  await openApp(page);
  await openFrames(page, [["1", 0, 0], ["2", 9, 0]], [["M1", "1", "2"]]);
  await selectFrames(page, ["M1"]);
  await menu(page, "Edit", "Divide Frames");
  const dlg = page.getByRole("dialog", { name: "Divide Frames (1 frame)" });
  await expect(dlg.getByLabel("Divide into frames of equal length")).toBeChecked();
  await dlg.getByLabel("Number of frames").fill("1");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg.getByText("Enter a whole number of frames from 2 to 100.")).toBeVisible();
  await dlg.getByLabel("Number of frames").fill("3");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toBeHidden();
  let m = await model(page);
  expect(m.frames.map((f) => f.nodes.map((n) => m.nodes.find((x) => x.id === n)!.x))).toEqual([
    [0, 3],
    [3, 6],
    [6, 9],
  ]);
  // Each piece has its own label, and the frame's load.
  expect(new Set(m.frames.map((f) => f.label)).size).toBe(3);
  expect(m.load_patterns.find((p) => p.id === "Dead")!.frame_loads.map((l) => l.frame)).toEqual(m.frames.map((f) => f.id));
  await expect(page.getByRole("status")).toContainText("1 frame divided.");
  const sel = await page.evaluate(() => window.__osab!.state().selection.frames);
  expect(sel).toEqual(m.frames.map((f) => f.id));

  await page.keyboard.press("Control+z");
  m = await model(page);
  expect(m.frames.map((f) => f.id)).toEqual(["M1"]);
  expect(m.nodes).toHaveLength(2);
});

test("Divide Frames leaves a truss whole where it would need a new joint, and says so", async ({ page }) => {
  await openApp(page);
  await openFrames(page, [["1", 0, 0], ["2", 9, 0]], [["M1", "1", "2"]]);
  await page.evaluate(() => {
    const m = window.__osab!.state().model;
    window.__osab!.open(
      { ...m, frames: m.frames.map((f) => ({ ...f, type: "truss" as const })), load_patterns: m.load_patterns.map((p) => ({ ...p, frame_loads: [] })) },
      "truss.json",
    );
  });
  await selectFrames(page, ["M1"]);
  await menu(page, "Edit", "Divide Frames");
  const dlg = page.getByRole("dialog", { name: "Divide Frames (1 frame)" });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg.getByText("No selected frame was divided. 1 truss left whole")).toBeVisible();
  const m = await model(page);
  expect(m.frames.map((f) => f.id)).toEqual(["M1"]);
  expect(m.nodes).toHaveLength(2);
});

test("Divide Frames at crossings (Apply keeps the window) and at the visible grid lines", async ({ page }) => {
  await openApp(page);
  // Two beams crossing at (3, 3), and a third beam along y = 0 across the grid line x = 6.
  await openFrames(
    page,
    [["1", 0, 3], ["2", 9, 3], ["3", 3, 0], ["4", 3, 6], ["5", 0, 0.5], ["6", 12, 0.5]],
    [["M1", "1", "2"], ["M2", "3", "4"], ["M3", "5", "6"]],
  );
  await selectFrames(page, ["M1", "M2"]);
  await menu(page, "Edit", "Divide Frames");
  const dlg = page.getByRole("dialog", { name: "Divide Frames (2 frames)" });
  await dlg.getByLabel("Break at the selected joints and where the selected frames meet or cross").check();
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  let m = await model(page);
  expect(m.frames).toHaveLength(5);
  const mid = m.nodes.find((n) => n.x === 3 && n.y === 3)!;
  expect(m.frames.filter((f) => f.nodes.includes(mid.id))).toHaveLength(4);
  await expect(page.getByRole("status")).toContainText("2 frames divided.");
  // Clicked away (a notice may lie over the window's buttons).
  await page.getByRole("status").click({ position: { x: 4, y: 4 } });
  // The window stays, now for the four pieces; nothing more to break them at.
  await expect(page.getByRole("dialog", { name: "Divide Frames (4 frames)" })).toBeVisible();
  await page.getByRole("dialog", { name: "Divide Frames (4 frames)" }).getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByRole("dialog").getByText("No selected frame was divided (nothing to break them at).")).toBeVisible();
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // The third beam at the grid lines: it crosses x = 6 (its ends lie on x = 0 and 12).
  await selectFrames(page, ["M3"]);
  await menu(page, "Edit", "Divide Frames");
  const grid = page.getByRole("dialog", { name: "Divide Frames (1 frame)" });
  await grid.getByLabel("Break where they cross the visible grid lines").check();
  await grid.getByRole("button", { name: "OK", exact: true }).click();
  m = await model(page);
  expect(m.frames).toHaveLength(6);
  const xs = m.frames
    .filter((f) => f.nodes.every((n) => m.nodes.find((x) => x.id === n)!.y === 0.5))
    .map((f) => f.nodes.map((n) => m.nodes.find((x) => x.id === n)!.x));
  expect(xs).toEqual([
    [0, 6],
    [6, 12],
  ]);
});
