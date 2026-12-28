// Edit > Move and Edit > Replicate: the offset's dX, dY and dZ one per row.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("Move and Replicate show the offset's coordinates one per row", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "move.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", x: 6 }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
    },
  );
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "F1" }], "replace"));
  for (const item of ["Move", "Replicate"]) {
    await menu(page, "Edit", item);
    const dlg = page.getByRole("dialog");
    const boxes = await Promise.all(["dX", "dY", "dZ"].map(async (l) => (await dlg.getByLabel(l, { exact: true }).boundingBox())!));
    // The same column, each field below the one before.
    expect(Math.abs(boxes[1].x - boxes[0].x)).toBeLessThan(1);
    expect(Math.abs(boxes[2].x - boxes[0].x)).toBeLessThan(1);
    expect(boxes[1].y).toBeGreaterThan(boxes[0].y + boxes[0].height / 2);
    expect(boxes[2].y).toBeGreaterThan(boxes[1].y + boxes[1].height / 2);
    // Still typed in and applied as before.
    if (item === "Move") {
      await dlg.getByLabel("dZ", { exact: true }).fill("2");
      await dlg.getByRole("button", { name: "OK", exact: true }).click();
      const z = await page.evaluate(() => window.__osab!.state().model.nodes.map((n) => n.z ?? 0));
      expect(z).toEqual([2, 2]);
    } else await dlg.getByRole("button", { name: "Cancel", exact: true }).click();
  }
});
