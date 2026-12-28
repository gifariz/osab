// The app's view state is kept in the model file (gui section): the views and their layout, where each looks from,
// the hidden and selected objects and the display settings. Moving a view does not mark the model changed; Save
// writes what is shown, and opening the file shows it again.

import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";

import { bench, menu, openApp } from "./helpers";

test("views, cameras, hidden and selected objects and display settings are saved in the file and come back", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b24.json"), bench("b24_slab_on_columns", "model.json"));
  const state = () => page.evaluate(() => window.__osab!.state());
  const camera = () => page.evaluate(() => window.__osab!.camera());

  // A plan view and a 3D view beside it, the 3D one zoomed in; then as tabs.
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await menu(page, "View", "Add View");
  await expect(page.locator("[data-testid=viewport]")).toHaveCount(2);
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("osab-zoom", { detail: 2 })));
  await menu(page, "View", "Views as Tabs");
  await expect(page.locator("[data-testid=viewport]")).toHaveCount(1);
  const zoomed = (await camera())!;
  expect(zoomed.half).toBeGreaterThan(0);

  // A member hidden, a joint selected, values shown on diagrams with two decimals.
  const m = (await state()).model;
  const frame = m.frames[0].id;
  const joint = m.nodes.find((n) => !m.frames[0].nodes.includes(n.id))!.id;
  await page.evaluate(
    ([f, n]) => {
      const s = window.__osab!.state();
      s.hide({ frames: [f] });
      s.select([{ kind: "node", id: n }], "replace");
      s.setDisplay({ showValues: true, decimals: 2 });
    },
    [frame, joint],
  );
  // None of it marks the model changed.
  expect((await state()).dirty).toBe(false);

  // Another tab and back: the 3D view looks from where it did.
  const tabs = page.getByRole("tablist", { name: "Views" });
  await tabs.getByRole("tab").nth(0).click();
  await tabs.getByRole("tab").nth(1).click();
  const back = (await camera())!;
  expect(back.half).toBeCloseTo(zoomed.half, 6);
  back.target.forEach((v, i) => expect(v).toBeCloseTo(zoomed.target[i], 6));

  // Save and Open by clicking (a key press can be lost on a busy machine).
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Save", exact: true }).click()]);
  const saved = JSON.parse(readFileSync((await download.path())!, "utf8"));
  expect(saved.gui.views.map((v: { kind: string }) => v.kind)).toEqual(["plan", "3d"]);
  expect(saved.gui.views[1].camera.half).toBeCloseTo(zoomed.half, 6);
  expect([saved.gui.activeView, saved.gui.viewLayout]).toEqual([1, "tabs"]);
  expect(saved.gui.hidden).toEqual({ frames: [frame] });
  expect(saved.gui.selection).toEqual({ nodes: [joint] });
  expect(saved.gui.display).toMatchObject({ showValues: true, decimals: 2 });

  // A new model forgets it all; opening the file brings it back.
  await page.evaluate((mm) => window.__osab!.open(mm, "other.json"), bench("b24_slab_on_columns", "model.json"));
  expect((await state()).views).toHaveLength(1);
  // An "unsaved changes" question is answered yes, so the file chooser always opens.
  page.on("dialog", (d) => void d.accept());
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), menu(page, "File", "Open…")]);
  await chooser.setFiles({ name: "views.osab", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(saved)) });
  await expect(page.locator("html")).toHaveAttribute("data-title", "views.osab - OSAB");
  const s = await state();
  expect(s.views.map((v) => v.kind)).toEqual(["plan", "3d"]);
  expect([s.activeView, s.viewLayout]).toEqual([1, "tabs"]);
  expect(s.hidden.frames).toEqual([frame]);
  expect(s.selection.nodes).toEqual([joint]);
  expect([s.display.showValues, s.display.decimals]).toEqual([true, 2]);
  await expect.poll(async () => (await camera())!.half).toBeCloseTo(zoomed.half, 6);
  const opened = (await camera())!;
  opened.target.forEach((v, i) => expect(v).toBeCloseTo(zoomed.target[i], 6));
  opened.forward.forEach((v, i) => expect(v).toBeCloseTo(zoomed.forward[i], 6));
});
