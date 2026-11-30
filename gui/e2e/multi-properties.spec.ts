// Properties of several objects (ROADMAP 19a): shared values, or Varies; an edit applies to all of them.

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("several selected frames show shared values or Varies, and a change applies to all", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "1" }, { kind: "frame", id: "2" }], "replace"));
  const props = page.getByLabel("Assignments and loads");
  await expect(props.getByLabel("Section", { exact: true })).toHaveValue("\u0000varies");
  await props.getByLabel("Section", { exact: true }).selectOption("BEAM");
  const sections = () => page.evaluate(() => window.__osab!.state().model.frames.map((f) => f.section));
  expect(await sections()).toEqual(["BEAM", "BEAM", "COL"]);
  await expect(props.getByLabel("Section", { exact: true })).toHaveValue("BEAM");
  // A mix of kinds shows only the counts.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "node", id: "1" }], "add"));
  await expect(page.getByLabel("Assignments and loads")).toHaveCount(0);
});
