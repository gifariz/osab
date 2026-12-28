// Define > Time Functions, in the browser build: values typed at equal steps, then a
// record file picked (two header lines left out), whose values the browser keeps inside the model; both plotted.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("time functions typed and read from a record file", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "time.json"), { materials: [], sections: [], frames: [], nodes: [{ id: "A" }], load_patterns: [{ id: "P" }] });
  const dlg = page.getByRole("dialog");
  await menu(page, "Define", "Time Functions");

  // Values at equal steps.
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "RAMP");
  await fill(page, "Step", "0.5");
  await dlg.getByLabel("Values (separated by spaces, commas or lines)", { exact: true }).fill("0 0.5, 1\n1");
  await expect(dlg.getByRole("img", { name: "The time function" }).locator("path.curve")).toHaveCount(1);
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).time_functions).toEqual([{ id: "RAMP", dt: 0.5, values: [0, 0.5, 1, 1] }]);

  // A record file: two header lines, then values at a step of 0.01.
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "GM1");
  await dlg.getByLabel("Defined by", { exact: true }).selectOption("file");
  await fill(page, "Header lines left out", "2");
  await fill(page, "Step", "0.01");
  const chooser = page.waitForEvent("filechooser");
  await dlg.getByRole("button", { name: "Choose…" }).click();
  await (await chooser).setFiles({ name: "GM1.txt", mimeType: "text/plain", buffer: Buffer.from("A RECORD\nNPTS=5 DT=0.01\n0.0 0.01 -0.02\n0.03, -0.01\n") });
  await expect(dlg.getByText("5 values read.")).toBeVisible();
  // The browser keeps the values inside: the box is ticked and cannot be cleared.
  await expect(dlg.getByLabel("Keep a copy of the values inside the model", { exact: true })).toBeChecked();
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).time_functions![1]).toEqual({ id: "GM1", dt: 0.01, values: [0, 0.01, -0.02, 0.03, -0.01], file: "GM1.txt", skip: 2, columns: "values" });

  // Deleting the ramp.
  await dlg.getByLabel("Time function names", { exact: true }).selectOption("RAMP");
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  expect((await state(page)).time_functions!.map((f) => f.id)).toEqual(["GM1"]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});
