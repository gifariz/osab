// B78 by clicking: two of the benchmark's nonprismatic sections (a three-segment haunch with absolute ends and
// two variable segments) start as plain sections and are made again in Define > Frame Sections, shape
// Nonprismatic, from the other sections. The segments' pickers offer only ordinary sections other than the one
// edited; the sections they refer to cannot be deleted, and a rename carries into the segments. The analysis
// then matches the reference values.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, comparePublic, menu, openApp } from "./helpers";

const bench = (f: string) => benchFile("b78_nonprismatic_sections", f);

interface Row {
  start: string;
  end: string;
  kind: "abs" | "var";
  value: string;
  ei33?: string;
}

/** Gives section `id` the shape Nonprismatic with these segments, and applies. */
async function makeNonprismatic(page: Page, id: string, rows: Row[]) {
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Sections").selectOption(id);
  await dlg.getByLabel("Section shape").selectOption("nonprismatic");
  // The section's own properties, stiff zone and modifiers are not asked for.
  await expect(dlg.getByLabel("Area A")).toHaveCount(0);
  await expect(dlg.getByText("Stiff zone in the floor over columns")).toHaveCount(0);
  for (let i = 1; i < rows.length; i++) await dlg.getByRole("button", { name: "Add segment" }).click();
  for (const [i, r] of rows.entries()) {
    const n = i + 1;
    await dlg.getByLabel(`Segment ${n} start section`).selectOption(r.start);
    await dlg.getByLabel(`Segment ${n} end section`).selectOption(r.end);
    await dlg.getByLabel(`Segment ${n} length type`).selectOption(r.kind);
    await dlg.getByLabel(`Segment ${n} length`, { exact: true }).fill(r.value);
    await dlg.getByLabel(`Segment ${n} EI33 variation`).selectOption(r.ei33 ?? "linear");
  }
  await dlg.getByRole("button", { name: "Apply" }).click();
  await expect(dlg.getByText(`Section ${id}`)).toBeVisible();
}

test("B78: nonprismatic sections made by clicking from other sections match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("model.json");
  // NP3 and NP5 become plain sections (R1's numbers), to be made again from their segments.
  const r1 = model.sections.find((s: { id: string }) => s.id === "R1");
  for (const s of model.sections) {
    if (s.id !== "NP3" && s.id !== "NP5") continue;
    delete s.nonprismatic;
    Object.assign(s, { A: r1.A, I22: r1.I22, I33: r1.I33, J: r1.J });
  }
  await page.evaluate((m) => window.__osab!.open(m, "b78.json"), model);
  await menu(page, "Define", "Frame Sections");
  const dlg = page.getByRole("dialog");

  await makeNonprismatic(page, "NP5", [
    { start: "R1", end: "R2", kind: "var", value: "1", ei33: "cubic" },
    { start: "R2", end: "R2", kind: "var", value: "2" },
  ]);
  // A segment offers only ordinary sections other than the one edited: not NP3 itself, not NP5 (now nonprismatic).
  await dlg.getByLabel("Sections").selectOption("NP3");
  await dlg.getByLabel("Section shape").selectOption("nonprismatic");
  await expect(dlg.getByLabel("Segment 1 start section").locator("option")).toHaveText(["R1", "R2", "R3", "R1M", "R2M"]);
  await makeNonprismatic(page, "NP3", [
    { start: "R1", end: "R2", kind: "abs", value: "1.5", ei33: "cubic" },
    { start: "R2", end: "R2", kind: "var", value: "1" },
    { start: "R2", end: "R1", kind: "abs", value: "1.5", ei33: "cubic" },
  ]);

  // The segments as the file has them.
  const sections = await page.evaluate(() => window.__osab!.state().model.sections);
  for (const id of ["NP3", "NP5"]) {
    const want = bench("model.json").sections.find((s: { id: string }) => s.id === id).nonprismatic;
    expect(sections.find((s) => s.id === id)!.nonprismatic, id).toEqual(want);
  }
  // A section opened again shows its segments.
  await dlg.getByLabel("Sections").selectOption("NP5");
  await expect(dlg.getByLabel("Section shape")).toHaveValue("nonprismatic");
  await expect(dlg.getByLabel("Segment 2 length", { exact: true })).toHaveValue("2");

  // R3 is used by no frame, but NP2 refers to it: no delete, a clear message.
  await dlg.getByLabel("Sections").selectOption("R3");
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Section R3 is a segment end of nonprismatic section(s) NP2; change or delete those first.")).toBeVisible();
  expect(await page.evaluate(() => window.__osab!.state().model.sections.some((s) => s.id === "R3"))).toBe(true);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete", { timeout: 60_000 });
  expect(await comparePublic(page, "b78_nonprismatic_sections")).toBeGreaterThan(0);

  // A rename of a referred section carries into the segments.
  await menu(page, "Define", "Frame Sections");
  await dlg.getByLabel("Sections").selectOption("R2");
  await dlg.getByLabel("Name", { exact: true }).fill("R2X");
  await dlg.getByRole("button", { name: "Apply" }).click();
  await expect(dlg.getByText("Section R2X")).toBeVisible();
  const np3 = await page.evaluate(() => window.__osab!.state().model.sections.find((s) => s.id === "NP3")!.nonprismatic!.segments);
  expect(np3.map((g) => [g.start, g.end])).toEqual([
    ["R1", "R2X"],
    ["R2X", "R2X"],
    ["R2X", "R1"],
  ]);
});
