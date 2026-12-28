// The web demo (the app in a browser): the twisting tower example on the first visit, the welcome and the
// example models, the notice in the status bar, the way to the Windows app, saving by download and opening by upload, and the browser's
// file-size check.

import { closeSync, ftruncateSync, mkdtempSync, openSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { expect, test } from "@playwright/test";

import { exampleIds, menu, openApp, newModelSteps, comparePublic } from "./helpers";

// A first visit: nothing in browser storage.
test.use({ storageState: { cookies: [], origins: [] } });

test("every visit: the twisting tower example opens and matches the benchmark values; the welcome is under Help", async ({ page }) => {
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

test("Download for Windows: links to this version's files, opened beside the app; the model stays as it is", async ({ page, context }) => {
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  // The release's site is not asked by the test.
  await context.route("https://github.com/**", (route) => route.fulfill({ contentType: "text/html", body: "the release" }));
  await openApp(page);
  await page.evaluate(() => window.__osab!.state().edit((m) => ({ ...m, nodes: [...m.nodes, { id: "NEW1", x: 90, y: 0, z: 0 }] })));
  const button = page.locator(".menubar").getByRole("button", { name: "Download for Windows" });
  await expect(button).toContainText("Download for Windows");
  await button.click();
  const dialog = page.getByRole("dialog", { name: `OSAB ${version} for Windows, free` });
  const files = `https://github.com/gifariz/osab/releases/download/v${version}`;
  await expect(dialog.getByRole("link", { name: "Portable app" })).toHaveAttribute("href", `${files}/OSAB-portable.exe`);
  await expect(dialog.getByRole("link", { name: "Installer" })).toHaveAttribute("href", `${files}/OSAB_${version}_x64-setup.exe`);
  await expect(dialog.getByRole("link", { name: "Other files and release notes on GitHub" })).toHaveAttribute("href", `https://github.com/gifariz/osab/releases/tag/v${version}`);
  for (const name of ["Portable app", "Installer", "Other files"]) {
    const [tab] = await Promise.all([page.waitForEvent("popup"), dialog.getByRole("link", { name }).click()]);
    await expect(tab).toHaveURL(/^https:\/\/github\.com\/gifariz\/osab\/releases\//);
    await tab.close();
  }
  expect(await page.evaluate(() => window.__osab!.state().model.nodes.some((n) => n.id === "NEW1"))).toBe(true);
  // Escape closes the window; the model is as it was.
  const before = await page.evaluate(() => JSON.stringify(window.__osab!.state().model));
  await dialog.getByRole("link", { name: "Portable app" }).focus();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  expect(await page.evaluate(() => JSON.stringify(window.__osab!.state().model))).toBe(before);

  // On a narrow screen the icon alone, in sight, its name kept as the tooltip.
  await page.setViewportSize({ width: 420, height: 800 });
  await expect(button).toBeInViewport({ ratio: 1 });
  await expect(button.locator(".label")).toBeHidden();
  await expect(button).toHaveAttribute("title", "Download for Windows");
  await page.setViewportSize({ width: 1280, height: 800 });

  // The same button in the welcome.
  await menu(page, "Help", "Web Demo");
  await page.getByRole("dialog", { name: "Welcome to the OSAB web demo" }).getByRole("button", { name: "Download for Windows" }).click();
  await expect(dialog).toBeVisible();
});

test("a model above the browser's limit: the message has the button for the Windows app", async ({ page }) => {
  await openApp(page);
  // A chain of 8,101 joints.
  await page.evaluate(() => {
    const nodes = Array.from({ length: 8101 }, (_, i) => ({ id: `${i}`, x: i % 90, y: Math.floor(i / 90), z: 0 }));
    const frames = nodes.slice(1).map((n, i) => ({ id: `F${n.id}`, type: "frame", nodes: [`${i}`, n.id], material: "S", section: "R" }));
    window.__osab!.open({ materials: [{ id: "S", E: 200e6, nu: 0.3 }], sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 }], nodes, frames, supports: [{ node: "0", fix: "fixed" }], load_patterns: [{ id: "P", node_loads: [{ node: "9", fz: -1 }] }], load_cases: [{ id: "P", loads: [{ pattern: "P", scale: 1 }] }] }, "large.json");
  });
  await page.keyboard.press("F5");
  const notice = page.getByRole("status");
  await expect(notice).toContainText("This model has 8101 analysis joints; the browser version solves up to 8000.", { timeout: 60_000 });
  // It stays (other errors go after nine seconds) until it is clicked.
  await page.waitForTimeout(10_000);
  await expect(notice).toBeVisible();
  await notice.getByRole("button", { name: "Download for Windows" }).click();
  await expect(page.getByRole("dialog", { name: /for Windows, free/ })).toBeVisible();
});

for (const width of [375, 600]) {
  for (const [lang, names] of Object.entries({
    en: { assign: "Assign", display: "Display", loads: "Show Loads", options: "Options", preferences: "Preferences", help: "Help", about: "About OSAB", download: "Download for Windows" },
    id: { assign: "Tetapkan", display: "Tampilkan", loads: "Tampilkan Beban", options: "Opsi", preferences: "Preferensi", help: "Bantuan", about: "Tentang OSAB", download: "Unduh untuk Windows" },
  })) {
    test(`a screen ${width} wide, ${lang}: every menu and the download button can be reached and used`, async ({ page }) => {
      await page.setViewportSize({ width, height: 800 });
      await openApp(page);
      await page.evaluate((l) => window.__osab!.prefs().set({ lang: l as "en" | "id" }), lang);
      const bar = page.locator(".menubar");
      const button = bar.getByRole("button", { name: names.download });
      await expect(button).toBeInViewport({ ratio: 1 });
      // Every menu's title is in sight and free from edge to edge.
      const covered = await bar.locator(".menu-title").evaluateAll((all) =>
        all.filter((e) => {
          const r = e.getBoundingClientRect();
          return [r.left + 2, r.right - 2].some((x) => document.elementFromPoint(x, (r.top + r.bottom) / 2) !== e);
        }).map((e) => e.textContent),
      );
      expect(covered).toEqual([]);
      // Each opened by click, whole on the screen, one entry chosen.
      for (const [title, entry] of [[names.display, names.loads], [names.options, names.preferences], [names.help, names.about]]) {
        await bar.getByRole("button", { name: title, exact: true }).click();
        const box = (await bar.getByRole("menu").boundingBox())!;
        expect(box.x).toBeGreaterThanOrEqual(0);
        expect(box.x + box.width).toBeLessThanOrEqual(width);
        await page.getByRole("menuitem", { name: new RegExp(`^✓?${entry}`) }).click();
        await expect(page.getByRole("dialog")).toBeVisible();
        await page.keyboard.press("Escape");
        await expect(page.getByRole("dialog")).toHaveCount(0);
      }
      // A submenu opens on the screen too, its item staying in sight.
      await bar.getByRole("button", { name: names.assign, exact: true }).click();
      const item = bar.locator(".submenu-item").first();
      await item.click();
      const sub = (await bar.locator(".menu-items.submenu").boundingBox())!;
      expect(sub.x).toBeGreaterThanOrEqual(0);
      expect(sub.x + sub.width).toBeLessThanOrEqual(width);
      expect(await item.evaluate((e) => { const r = e.getBoundingClientRect(); return e.contains(document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2)); })).toBe(true);
      await page.keyboard.press("Escape");
      await button.click();
      await expect(page.getByRole("dialog", { name: /Windows, (free|gratis)/ })).toBeVisible();
    });
  }
}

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
  // The model as it is, with the app's view state (views, the results display shown) in `gui`.
  const { views, activeView, viewLayout, display, ...gui } = saved.gui;
  expect(views).toHaveLength(1);
  expect([activeView, viewLayout, display.mode]).toEqual([0, "side", "deformed"]);
  // (The example has no gui section of its own.)
  const { gui: _, ...rest } = saved;
  expect(Object.keys(gui).length ? { ...rest, gui } : rest).toEqual(await page.evaluate(() => window.__osab!.state().model));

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
  // The message stays, with the button for the Windows app.
  await expect(page.getByRole("status").getByRole("button", { name: "Download for Windows" })).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-title", "B80 twisting tower.osab - OSAB");
  rmSync(dir, { recursive: true, force: true });
});

test("the portal frame example opens with the app's names and labels and matches the benchmark values", async ({ page }) => {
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
