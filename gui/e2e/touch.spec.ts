// The model view on a touchscreen (real touch events through the browser): two fingers turn the 3D view,
// a pinch zooms, a long press opens the menu; none of them selects anything.

import { expect, test, type Page } from "@playwright/test";

import { openApp } from "./helpers";

type Touch = { x: number; y: number; id: number };

async function touchscreen(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  const send = (type: "touchStart" | "touchMove" | "touchEnd", touchPoints: Touch[]) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints });
  /** Fingers from `from` to `to` (same ids), in steps, then lifted. */
  const gesture = async (from: Touch[], to: Touch[], steps = 8) => {
    await send("touchStart", from);
    for (let k = 1; k <= steps; k++) {
      await send("touchMove", from.map((p, i) => ({ id: p.id, x: p.x + ((to[i].x - p.x) * k) / steps, y: p.y + ((to[i].y - p.y) * k) / steps })));
    }
    await send("touchEnd", []);
  };
  return { send, gesture };
}

test("two fingers turn and zoom the 3D view, a long press opens the menu", async ({ page }) => {
  await openApp(page);
  // A 6 x 6 m floor frame: something on screen to measure the view by.
  await page.evaluate(
    (m) => window.__osab!.open(m, "touch.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", x: 6 }, { id: "3", x: 6, y: 6 }, { id: "4", y: 6 }],
      frames: [
        { id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "F2", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "F3", type: "frame", nodes: ["3", "4"], material: "S", section: "R" },
      ],
    },
  );
  await expect.poll(() => page.evaluate(() => window.__osab!.project([6, 6, 0]) !== null)).toBe(true);
  const box = (await page.getByTestId("viewport").boundingBox())!;
  const cx = box.x + box.width / 2;
  const cy = box.y + box.height / 2;
  const at = (p: [number, number, number]) => page.evaluate((q) => window.__osab!.project(q)!, p);
  const span = async () => {
    const [a, b] = [await at([0, 0, 0]), await at([6, 6, 0])];
    return Math.hypot(a.x - b.x, a.y - b.y);
  };
  const { send, gesture } = await touchscreen(page);

  // Two fingers dragged right together: the 3D view turns (the grid's corners move on screen, nothing is selected).
  const before = await at([6, 6, 0]);
  await gesture([{ x: cx - 40, y: cy, id: 1 }, { x: cx + 40, y: cy, id: 2 }], [{ x: cx + 60, y: cy, id: 1 }, { x: cx + 140, y: cy, id: 2 }]);
  const after = await at([6, 6, 0]);
  expect(Math.hypot(after.x - before.x, after.y - before.y)).toBeGreaterThan(10);
  const selection = await page.evaluate(() => window.__osab!.state().selection);
  expect([...selection.nodes, ...selection.frames, ...selection.areas]).toEqual([]);

  // A pinch out about the middle: the model grows on screen.
  const small = await span();
  await gesture([{ x: cx - 30, y: cy, id: 1 }, { x: cx + 30, y: cy, id: 2 }], [{ x: cx - 90, y: cy, id: 1 }, { x: cx + 90, y: cy, id: 2 }]);
  expect(await span()).toBeGreaterThan(small * 1.8);

  // A long press on the view: the menu the right button opens.
  await send("touchStart", [{ x: box.x + 20, y: box.y + box.height - 20, id: 3 }]);
  await expect(page.getByRole("menu")).toBeVisible({ timeout: 3000 });
  await send("touchEnd", []);
  await expect(page.getByRole("menu")).toBeVisible();
});
