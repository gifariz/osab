// Box selection in the model view: dragged left to right a box takes what lies wholly inside it, dragged right to
// left everything it touches; with Shift held either takes those objects off the selection. A floor whose one edge
// lies in the box is not wholly inside it: only the crossing box takes it.

import { expect, test } from "@playwright/test";

import { openApp, screen } from "./helpers";

test("a box selects by its direction, and Shift makes it deselect", async ({ page }) => {
  await openApp(page);
  // Two beams in a row: the box covers beam F1 and half of F2, and the edge of floor A1 along F1.
  await page.evaluate(
    (m) => window.__osab!.open(m, "box.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", x: 6 }, { id: "3", x: 12 }, { id: "4", x: 6, y: 6 }, { id: "5", y: 6 }],
      frames: [
        { id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "F2", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
      ],
      area_sections: [{ id: "SL", type: "shell-thin", material: "S", thickness: 0.2 }],
      areas: [{ id: "A1", nodes: ["1", "2", "4", "5"], section: "SL" }],
    },
  );
  const pts = [await screen(page, [0, 0, 0]), await screen(page, [6, 0, 0]), await screen(page, [9, 0, 0])];
  const end = await screen(page, [12, 0, 0]);
  const m = 15;
  const [left, right] = [Math.min(...pts.map((p) => p.x)) - m, Math.max(...pts.map((p) => p.x)) + m];
  const [top, bottom] = [Math.min(...pts.map((p) => p.y)) - m, Math.max(...pts.map((p) => p.y)) + m];
  // Joints 3, 4 and 5 lie outside the box.
  const outside = (p: { x: number; y: number }) => p.x < left || p.x > right || p.y < top || p.y > bottom;
  expect(outside(end)).toBe(true);
  expect(outside(await screen(page, [6, 6, 0])) && outside(await screen(page, [0, 6, 0]))).toBe(true);
  // The box from one side to the other: `fromLeft` is decided on screen, whichever way the model shows.
  const drag = async (fromLeft: boolean, shift = false) => {
    const [x0, x1] = fromLeft ? [left, right] : [right, left];
    await page.mouse.move(x0, top);
    if (shift) await page.keyboard.down("Shift");
    await page.mouse.down();
    await page.mouse.move(x1, bottom, { steps: 6 });
    await page.mouse.up();
    if (shift) await page.keyboard.up("Shift");
  };
  const selected = () =>
    page.evaluate(() => {
      const s = window.__osab!.state().selection;
      return { frames: [...s.frames].sort(), nodes: [...s.nodes].sort(), areas: [...s.areas].sort() };
    });
  const clear = () => page.evaluate(() => window.__osab!.state().select([], "replace"));

  await drag(true);
  expect(await selected()).toEqual({ frames: ["F1"], nodes: ["1", "2"], areas: [] });
  await clear();
  await drag(false);
  expect(await selected()).toEqual({ frames: ["F1", "F2"], nodes: ["1", "2"], areas: ["A1"] });

  // Shift: left to right takes off what lies wholly inside, right to left what the box touches.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "F1" }, { kind: "frame", id: "F2" }, { kind: "node", id: "3" }], "replace"));
  await drag(true, true);
  expect(await selected()).toEqual({ frames: ["F2"], nodes: ["3"], areas: [] });
  await drag(false, true);
  expect(await selected()).toEqual({ frames: [], nodes: ["3"], areas: [] });
});
