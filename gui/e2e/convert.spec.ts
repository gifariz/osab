// File > Import and File > Export of text models (the converter in the browser's module): a text model's report
// comes first and its model opens only from it, as a new model in kN and m; the model is written back in both
// text formats, the slab format with its stories to choose.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { expect, test, type Page } from "@playwright/test";

import { menu, openApp } from "./helpers";

/** The converter's portal fixture with its lengths in mm (the import reads them into m). */
function portalInMm(): Buffer {
  const text = readFileSync(fileURLToPath(new URL("../../convert/tests/fixtures/etabs/portal.e2k", import.meta.url)), "utf8")
    .replace('UNITS  "KN"  "M"', 'UNITS  "KN"  "MM"')
    .replace("HEIGHT 4", "HEIGHT 4000")
    .replace('COORD 6 VISIBLE', 'COORD 6000 VISIBLE')
    .replace('POINT "2"  6 0', 'POINT "2"  6000 0');
  return Buffer.from(text, "utf8");
}

async function importFile(page: Page, name: string, buffer: Buffer) {
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), menu(page, "File", "Import…")]);
  await chooser.setFiles({ name, mimeType: "text/plain", buffer });
}

const state = (page: Page) =>
  page.evaluate(() => {
    const s = window.__osab!.state();
    return { name: s.fileName, path: s.filePath, xs: s.model.nodes.map((n) => n.x).sort((a, b) => a - b), zs: s.model.nodes.map((n) => n.z) };
  });

test("a text model imports after its report; the model exports in both text formats", async ({ page }) => {
  await openApp(page);

  // Not a text model: said in the app's words.
  await importFile(page, "notes.e2k", Buffer.from("no model here\n"));
  await expect(page.getByRole("status")).toContainText("This file is not a model text file the app can import.");

  // The report first; the model is not open yet.
  await importFile(page, "portal_mm.e2k", portalInMm());
  const report = page.getByRole("dialog", { name: /Import report: portal_mm\.e2k/ });
  await expect(report).toBeVisible();
  await expect(report).not.toContainText("trademark");
  expect((await state(page)).name).not.toBe("portal_mm.osab");
  await report.getByRole("button", { name: "Open model" }).click();
  await expect(report).toBeHidden();
  // A new model file (never the text model's path), its lengths in m.
  const opened = await state(page);
  expect(opened.name).toBe("portal_mm.osab");
  expect(opened.path).toBeNull();
  expect(opened.xs[opened.xs.length - 1]).toBeCloseTo(6, 9);
  expect(Math.max(...opened.zs)).toBeCloseTo(4, 9);

  // The slab format: the stories to write, then the file and its report.
  await menu(page, "File", "Export…");
  let dialog = page.getByRole("dialog", { name: "Export the model" });
  await dialog.getByLabel("SAFE text model (.f2k)").check();
  await expect(dialog.getByLabel("L1")).toBeChecked();
  const [f2k] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export", exact: true }).click()]);
  expect(f2k.suggestedFilename()).toBe("portal_mm.f2k");
  expect(readFileSync(await f2k.path(), "utf8")).toContain("TABLE:");
  const written = page.getByRole("dialog", { name: /Export report: portal_mm\.f2k/ });
  await expect(written).toBeVisible();
  await written.getByRole("button", { name: "Close", exact: true }).click();
  await expect(page.getByRole("status")).toContainText("Written to portal_mm.f2k.");

  // The building format (the first choice).
  await menu(page, "File", "Export…");
  dialog = page.getByRole("dialog", { name: "Export the model" });
  await expect(dialog.getByLabel("ETABS text model (.e2k)")).toBeChecked();
  const [e2k] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export", exact: true }).click()]);
  expect(e2k.suggestedFilename()).toBe("portal_mm.e2k");
  const text = readFileSync(await e2k.path(), "utf8");
  expect(text).toContain("$ POINT COORDINATES");
  await page.getByRole("dialog", { name: /Export report: portal_mm\.e2k/ }).getByRole("button", { name: "Close", exact: true }).click();
});
