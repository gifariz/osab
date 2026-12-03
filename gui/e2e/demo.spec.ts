// The web demo (the app in a browser): the twisting tower example on the first visit, the welcome and the
// example models, the notice in the status bar, saving by download and opening by upload, and the browser's
// file-size check.

import { closeSync, ftruncateSync, mkdtempSync, openSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, test } from "@playwright/test";

import { exampleIds, menu, openApp, newModelSteps, comparePublic } from "./helpers";

// A first visit: nothing in browser storage.
test.use({ storageState: { cookies: [], origins: [] } });

test("every visit: the twisting tower example opens and matches the reference values; the welcome is under Help", async ({ page }) => {
  await openApp(page);
  await expect(page.locator("html")).toHaveAttribute("data-title", "B80 twisting tower.osab - OSAB");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator(".statusbar")).toContainText("Web demo");
  await page.keyboard.press("F5");
  // The tower's run takes some 6 s in a browser (longer while other checks run).
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.", { timeout: 90_000 });
  expect(await comparePublic(page, "b80_twisting_tower", exampleIds("b80_twisting_tower"))).toBeGreaterThan(0);

  // Every visit: a reload opens the example again. The welcome is under Help > Web Demo and in the status bar.
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-title", "B80 twisting tower.osab - OSAB");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await menu(page, "Help", "Web Demo");
  const welcome = page.getByRole("dialog", { name: "Welcome to the OSAB web demo" });
  await expect(welcome).toBeVisible();
  await expect(welcome).toContainText("OSAB is a tool for engineers");
  await expect(welcome).toContainText("Models of any size open and can be edited; the browser version runs analysis up to 8000 analysis joints");
  await welcome.getByRole("button", { name: "Close", exact: true }).click();
  await page.locator(".statusbar").getByRole("button", { name: /Web demo/ }).click();
  await expect(welcome).toBeVisible();
  await welcome.getByRole("button", { name: "Slab on columns (B24)" }).click();
  await expect(welcome).toBeHidden();
  await expect(page.locator("html")).toHaveAttribute("data-title", "B24 slab on columns.osab - OSAB");
});

test("the welcome switches the language", async ({ page }) => {
  await openApp(page);
  await menu(page, "Help", "Web Demo");
  await page.getByRole("dialog").getByLabel("Language").selectOption("id");
  await expect(page.getByRole("dialog", { name: "Selamat datang di demo web OSAB" })).toContainText(
    "OSAB adalah alat bagi insinyur",
  );
  await expect(page.locator(".statusbar")).toContainText("Demo web");
});

test("File > Open Example, Save downloads the model and Open loads it again", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "Open Example");
  await page.getByRole("dialog", { name: "Open Example" }).getByRole("button", { name: "Slab on columns (B24)" }).click();
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.");
  expect(await comparePublic(page, "b24_slab_on_columns", exampleIds("b24_slab_on_columns"))).toBeGreaterThan(0);

  const [download] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Control+s")]);
  expect(download.suggestedFilename()).toBe("B24 slab on columns.osab");
  const saved = JSON.parse(readFileSync((await download.path())!, "utf8"));
  expect(saved).toEqual(await page.evaluate(() => window.__osab!.state().model));

  await menu(page, "File", "New Model");

  await newModelSteps(page);
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-title", "Untitled.osab - OSAB");
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.keyboard.press("Control+o")]);
  await chooser.setFiles({ name: "slab.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(saved)) });
  await expect(page.locator("html")).toHaveAttribute("data-title", "slab.json - OSAB");
  expect(await page.evaluate(() => window.__osab!.state().model)).toEqual(saved);
});

test("a model file above 200 MB is refused", async ({ page }) => {
  await openApp(page);
  await expect(page.locator("html")).toHaveAttribute("data-title", "B80 twisting tower.osab - OSAB");
  // A sparse file on disk: quick to make, and the upload is checked by size before it is read. In its own
  // folder, so runs side by side do not share it.
  const dir = mkdtempSync(join(tmpdir(), "osab-big-"));
  const big = join(dir, "osab-big.json");
  const fd = openSync(big, "w");
  ftruncateSync(fd, 201_000_000);
  closeSync(fd);
  // File > Open from the menu (a key press can be lost on a busy machine); an "unsaved changes"
  // question is answered yes, so the file chooser always opens.
  page.on("dialog", (d) => void d.accept());
  await page.waitForFunction(() => window.__osab !== undefined);
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), menu(page, "File", "Open…")]);
  await chooser.setFiles(big);
  await expect(page.getByRole("status")).toContainText("osab-big.json is 201.0 MB; the browser version opens model files up to 200 MB.");
  await expect(page.locator("html")).toHaveAttribute("data-title", "B80 twisting tower.osab - OSAB");
  rmSync(dir, { recursive: true, force: true });
});

test("the portal frame example opens with the app's names and labels and matches the reference values", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "Open Example");
  await page.getByRole("dialog", { name: "Open Example" }).getByRole("button", { name: /\(B05\)/ }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.nodes.map((n) => n.id)).toEqual(["1", "2", "3", "4"]);
  expect(m.frames.map((f) => [f.id, f.label, ...f.nodes])).toEqual([["M1", "C1", "1", "2"], ["M2", "B1", "2", "3"], ["M3", "C2", "4", "3"]]);
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.");
  expect(await comparePublic(page, "b05_portal_frame", exampleIds("b05_portal_frame"))).toBeGreaterThan(0);
});

test("the toolbar's Display button opens Set Display Options (browsers keep Ctrl+W for the tab)", async ({ page }) => {
  await openApp(page);
  await page.locator(".menubar").getByRole("button", { name: "View", exact: true }).click();
  const item = page.getByRole("menuitem", { name: /Set Display Options/ });
  await expect(item).not.toContainText("Ctrl+W");
  await item.click();
  const dialog = page.getByRole("dialog", { name: "Set Display Options" });
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
  await page.locator(".toolbar").getByRole("button", { name: /Display/ }).click();
  await dialog.getByRole("tab", { name: "Object Assignments" }).click();
  await dialog.getByRole("group", { name: "Areas" }).getByLabel("Sections").check();
  await dialog.getByRole("button", { name: "OK" }).click();
  expect(await page.evaluate(() => window.__osab!.state().display.options.area.sections)).toBe(true);
});

test("Help > About OSAB shows the app's version", async ({ page }) => {
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  await openApp(page);
  await menu(page, "Help", "About OSAB");
  await expect(page.getByRole("dialog", { name: "About OSAB" })).toContainText(`OSAB ${version} (Open Structural Analysis`);
});
