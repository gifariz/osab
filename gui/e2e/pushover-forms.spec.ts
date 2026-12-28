// The pushover forms: a multilinear elastic law on a link property (its
// points table and the curve's preview), and a nonlinear case under displacement control of a monitor, saving
// steps; both kept in the model as the file format writes them.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("a multilinear law and a displacement-controlled case through the forms", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "pushover.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", x: 1 }, { id: "B" }],
      supports: [{ node: "A", fix: ["uy", "uz", "rx", "ry", "rz"] }, { node: "B", fix: "fixed" }],
      links: [{ id: "L", type: "linear", nodes: ["B", "A"], property: "LP" }],
      link_properties: [{ id: "LP", stiffness: { U1: 4000 } }],
      monitors: [{ id: "tip", joint: "A", dof: "UX" }],
      load_patterns: [{ id: "P", node_loads: [{ node: "A", fx: 100 }] }],
      load_cases: [{ id: "LIN", loads: [{ pattern: "P", scale: 1 }] }],
    },
  );
  const dlg = page.getByRole("dialog");

  // The link property: a multilinear law, three points typed in mm and kN, the preview drawn.
  await menu(page, "Define", "Link Properties");
  await dlg.getByLabel("Link properties", { exact: true }).selectOption("LP");
  await dlg.getByLabel("U1 in nonlinear cases", { exact: true }).selectOption("multilinear");
  await expect(dlg.getByRole("img", { name: "Force against U1" })).toBeVisible();
  for (const n of [5, 4]) await dlg.getByRole("button", { name: `Delete point ${n}`, exact: true }).click();
  await fill(page, "U1 of point 1", "-10");
  await fill(page, "Force of point 1", "-30");
  await fill(page, "U1 of point 2", "0");
  await fill(page, "Force of point 2", "0");
  await fill(page, "U1 of point 3", "20");
  await fill(page, "Force of point 3", "50");
  await expect(dlg.getByRole("img", { name: "Force against U1" }).locator("path.curve")).toHaveCount(1);
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  const law = (await state(page)).link_properties![0].nonlinear!.U1! as { law: string; points: [number, number][] };
  expect(law.law).toBe("multilinear");
  expect(law.points.map(([d, f]) => [Number(d.toFixed(9)), f])).toEqual([[-0.01, -30], [0, 0], [0.02, 50]]);
  // Without a point at (0, 0) it is refused, and the model keeps its law.
  await fill(page, "Force of point 2", "5");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await expect(page.getByText("The U1 multilinear law needs a point at (0, 0): no force without deformation.")).toBeVisible();
  expect(((await state(page)).link_properties![0].nonlinear!.U1! as { points: [number, number][] }).points[1]).toEqual([0, 0]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // A nonlinear case pushed by the monitor "tip" to 30 mm, saving 5 to 40 steps.
  await menu(page, "Define", "Load Cases");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("nonlinear");
  await fill(page, "Name", "PUSH");
  await dlg.getByLabel("Load applied", { exact: true }).selectOption("displacement");
  await dlg.getByLabel("Monitored displacement", { exact: true }).selectOption("monitor");
  await dlg.getByLabel("Monitor", { exact: true }).selectOption("tip");
  await fill(page, "Target (change from the case's start)", "30");
  await dlg.getByLabel("Save several steps", { exact: true }).check();
  await fill(page, "Least saved steps", "5");
  await fill(page, "Most saved steps", "40");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  const push = (await state(page)).load_cases.find((c) => c.id === "PUSH")!;
  expect(push.nonlinear!.control!.type).toBe("displacement");
  expect(push.nonlinear!.control!.monitor).toBe("tip");
  expect(push.nonlinear!.control!.target).toBeCloseTo(0.03, 12);
  expect(push.nonlinear!.save).toEqual({ min_steps: 5, max_steps: 40 });
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});
