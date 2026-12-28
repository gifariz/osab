// Analyze > Analysis Messages: the run's notes and warnings in a window of their own;
// the Results tab only says how many there are.

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("the run's messages are in Analyze > Analysis Messages, not in the Results tab", async ({ page }) => {
  await openApp(page);
  // A joint on a compression-only spring pulled up: the nonlinear case stops at once, with a warning.
  await page.evaluate(
    (m) => window.__osab!.open(m, "messages.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }],
      supports: [{ node: "A", fix: ["ux", "uy", "rx", "ry", "rz"] }],
      springs: [{ node: "A", uz: 1000, one_sided: { uz: "compression" } }],
      load_patterns: [{ id: "P", node_loads: [{ node: "A", fz: 7 }] }],
      load_cases: [
        { id: "LIN", loads: [{ pattern: "P", scale: 1 }] },
        { id: "N", loads: [{ pattern: "P", scale: 1 }], nonlinear: {} },
      ],
    },
  );
  const menuItem = async () => {
    await page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
    return page.getByRole("menuitem", { name: /Analysis Messages/ });
  };
  // No results yet: nothing to show.
  await expect(await menuItem()).toBeDisabled();
  await page.keyboard.press("Escape");

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("not every case reached its whole load");
  const count = await page.evaluate(() => window.__osab!.state().messages.length);
  expect(count).toBeGreaterThan(0);
  // The Results tab: how many, and a button; not the list.
  await expect(page.getByText(new RegExp(`The run gave ${count} messages?`))).toBeVisible();
  await expect(page.locator(".side-panel .messages, .panel .messages")).toHaveCount(0);
  await page.getByRole("button", { name: "Show Messages", exact: true }).click();
  const dlg = page.getByRole("dialog", { name: "Analysis Messages" });
  const list = dlg.getByRole("list", { name: "Analysis Messages" });
  await expect(list.getByRole("listitem")).toHaveCount(count);
  await expect(list.locator("li.warning").filter({ hasText: "Warning: nonlinear static case N" })).toHaveCount(1);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // The same window from the menu.
  await (await menuItem()).click();
  await expect(page.getByRole("dialog", { name: "Analysis Messages" }).getByRole("listitem")).toHaveCount(count);
});
