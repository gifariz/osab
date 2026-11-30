// Edit > Merge Frames: frames joined end to end in a straight line become one, with no window and no message; a
// chain that does not meet the conditions stays; Undo puts the frames back.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("Merge Frames joins a line of frames into one, silently, and leaves frames at an angle", async ({ page }) => {
  await openApp(page);
  // Joints along y = 0 at x = 0, 3, 6, 9 with beams M1-M3, each with the same load; an L of M4 and M5 along y = 6.
  await page.evaluate(() => {
    const base = window.__osab!.state().model;
    const n = (id: string, x: number, y: number) => ({ id, x, y, z: 4 });
    const f = (id: string, a: string, b: string) => ({ id, type: "frame" as const, nodes: [a, b] as [string, string], material: "Concrete", section: "FSEC1" });
    window.__osab!.open(
      {
        ...base,
        nodes: [n("1", 0, 0), n("2", 3, 0), n("3", 6, 0), n("4", 9, 0), n("5", 0, 6), n("6", 3, 6), n("7", 3, 9)],
        frames: [f("M1", "1", "2"), f("M2", "2", "3"), f("M3", "3", "4"), f("M4", "5", "6"), f("M5", "6", "7")],
        areas: [],
        supports: [],
        load_patterns: base.load_patterns.map((p) =>
          p.id === "Dead" ? { ...p, frame_loads: ["M1", "M2", "M3"].map((frame) => ({ type: "uniform" as const, frame, dir: "Z" as const, w: -5 })) } : p,
        ),
      },
      "merge.json",
    );
    window.__osab!.state().select(["M1", "M2", "M3", "M4", "M5"].map((id) => ({ kind: "frame" as const, id })), "replace");
  });
  await menu(page, "Edit", "Merge Frames");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.frames.map((x) => x.nodes)).toEqual([
    ["1", "4"],
    ["5", "6"],
    ["6", "7"],
  ]);
  // The joints between the merged beams went; the load is one load over the whole beam.
  expect(m.nodes.map((x) => x.id)).toEqual(["1", "4", "5", "6", "7"]);
  const merged = m.frames[0].id;
  expect(m.load_patterns.find((p) => p.id === "Dead")!.frame_loads).toEqual([{ type: "uniform", frame: merged, dir: "Z", w: -5 }]);
  expect(await page.evaluate(() => window.__osab!.state().selection.frames)).toEqual([merged, "M4", "M5"]);

  await page.keyboard.press("Control+z");
  m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.frames.map((x) => x.id)).toEqual(["M1", "M2", "M3", "M4", "M5"]);
  expect(m.nodes).toHaveLength(7);
});
