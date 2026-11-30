// Property modifiers by clicking: B44 (frames) and B45 (areas) are opened without their modifiers, every
// modifier is entered again through Define > Frame / Area Sections and Assign > Frame / Area Property
// Modifiers (objects picked in plan and elevation views), and all reference values are compared.

import { expect, test, type Page } from "@playwright/test";

import { bench, clickAt, fill, menu, screen, type Vec3, chooseTables, openApp, elevation, comparePublic } from "./helpers";

// The fields are labelled by their symbols (the long names are tooltips); mass and weight in words.
const FRAME_LABELS: Record<string, string> = {
  A: "A",
  As2: "As2",
  As3: "As3",
  J: "J",
  I22: "I22",
  I33: "I33",
  mass: "Mass",
  weight: "Weight",
};
const AREA_LABELS: Record<string, string> = {
  f11: "f11",
  f22: "f22",
  f12: "f12",
  m11: "m11",
  m22: "m22",
  m12: "m12",
  v13: "v13",
  v23: "v23",
  mass: "Mass",
  weight: "Weight",
};

type Mods = Record<string, number>;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = any;

async function fillModifiers(page: Page, labels: Record<string, string>, mods: Mods) {
  for (const [k, v] of Object.entries(mods)) await fill(page, labels[k], String(v));
}

/** Define > Frame or Area Sections: each section's modifiers, typed into its Property Modifiers window. */
async function sectionModifiers(page: Page, which: "Frame Sections" | "Area Sections", list: string, labels: Record<string, string>, sections: Json[]) {
  await menu(page, "Define", which);
  const dlg = page.getByRole("dialog", { name: which });
  for (const s of sections.filter((x) => x.modifiers)) {
    await dlg.getByLabel(list, { exact: true }).selectOption(s.id);
    await dlg.getByRole("button", { name: "Property Modifiers…" }).click();
    const win = page.getByRole("dialog", { name: "Property Modifiers" });
    for (const [k, v] of Object.entries(s.modifiers as Mods)) await win.getByLabel(labels[k], { exact: true }).fill(String(v));
    if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/modifiers-${which.replace(" ", "-")}.png` });
    await win.getByRole("button", { name: "OK", exact: true }).click();
    await expect(win).toHaveCount(0);
    await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  }
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
}

/** Wheel-zooms towards the middle of `points` until they spread over at least 300 pixels. */
async function zoomTo(page: Page, points: Vec3[]) {
  const mid = [0, 1, 2].map((k) => points.reduce((s, p) => s + p[k], 0) / points.length) as Vec3;
  for (let step = 0; step < 30; step++) {
    const s = await Promise.all(points.map((p) => screen(page, p)));
    const spread = Math.max(...s.flatMap((a) => s.map((b) => Math.hypot(a.x - b.x, a.y - b.y))));
    if (spread >= 300) return;
    const c = await screen(page, mid);
    await page.mouse.move(c.x, c.y);
    await page.mouse.wheel(0, -200);
  }
}

/** Zooms in, clicks the given points (one per object), then Assign > <item> with `mods`, and fits the view again. */
async function assignByClicking(page: Page, points: Vec3[], item: string, labels: Record<string, string>, mods: Mods, count: number) {
  if (points.length > 1) await zoomTo(page, points);
  for (const p of points) await clickAt(page, p);
  const state = await page.evaluate(() => window.__osab!.state().selection);
  expect(state.frames.length + state.areas.length).toBe(count);
  await menu(page, "Assign", item);
  await fillModifiers(page, labels, mods);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/modifiers-assign-${count}.png` });
  await page.getByRole("dialog").getByRole("button", { name: "OK", exact: true }).click();
  await page.keyboard.press("Escape");
  await page.locator(".toolbar").getByRole("button", { name: "Fit" }).click();
}

/** The model with every `modifiers` field taken out. */
function stripped(model: Json, lists: string[]) {
  const m = structuredClone(model);
  for (const l of lists) for (const x of m[l] ?? []) delete x.modifiers;
  return m;
}

const stripModifiers = (list: Json[]) => list.map((x) => x.modifiers ?? null);

test("frame property modifiers B44 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b44_frame_modifiers", "model.json");
  await page.evaluate((m) => window.__osab!.open(m, "b44.json"), stripped(model, ["sections", "frames"]));

  await sectionModifiers(page, "Frame Sections", "Sections", FRAME_LABELS, model.sections);

  // C1 in the elevation at Y = 0; C3 and the beam in the one at Y = 8.
  const frame = (id: string) => model.frames.find((e: Json) => e.id === id);
  const xyz = (id: string): Vec3 => {
    const n = model.nodes.find((x: Json) => x.id === id);
    return [n.x ?? 0, n.y ?? 0, n.z ?? 0];
  };
  const middle = (id: string): Vec3 => {
    const [a, b] = frame(id).nodes.map(xyz);
    return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
  };
  await elevation(page, "X-Z");
  await assignByClicking(page, [middle("C1")], "Frame Property Modifiers", FRAME_LABELS, frame("C1").modifiers, 1);
  await page.keyboard.press("PageUp");
  await assignByClicking(page, [middle("C3")], "Frame Property Modifiers", FRAME_LABELS, frame("C3").modifiers, 1);
  await assignByClicking(page, [middle("B1")], "Frame Property Modifiers", FRAME_LABELS, frame("B1").modifiers, 1);

  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(stripModifiers(m.sections)).toEqual(stripModifiers(model.sections));
  expect(stripModifiers(m.frames)).toEqual(stripModifiers(model.frames));

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b44_frame_modifiers")).toBeGreaterThan(0);

  // The model table lists what was assigned.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Frame Modifiers"]);
  await expect(page.getByTestId("table-frameModifiers").locator("tbody tr")).toHaveCount(6);
});

test("area property modifiers B45 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b45_area_modifiers", "model.json");
  await page.evaluate((m) => window.__osab!.open(m, "b45.json"), stripped(model, ["area_sections", "areas"]));

  await sectionModifiers(page, "Area Sections", "Area Sections", AREA_LABELS, model.area_sections);

  const xyz = new Map<string, Vec3>(model.nodes.map((n: Json) => [n.id, [n.x ?? 0, n.y ?? 0, n.z ?? 0]]));
  const centre = (a: Json): Vec3 => {
    const p = a.nodes.map((id: string) => xyz.get(id)!);
    return [0, 1, 2].map((k) => p.reduce((s: number, q: Vec3) => s + q[k], 0) / p.length) as Vec3;
  };
  // Areas with the same own modifiers, in groups.
  const groups = new Map<string, Json[]>();
  for (const a of model.areas.filter((x: Json) => x.modifiers)) {
    const key = JSON.stringify(a.modifiers);
    groups.set(key, [...(groups.get(key) ?? []), a]);
  }
  // Floors at Z = 0 in the plan (the lowest story), the wall in the elevation through Y = 20.
  await page.getByRole("button", { name: "Plan" }).click();
  const stories = await page.evaluate(() => window.__osab!.state().view.at);
  for (let z = stories; z > 0; z = await page.evaluate(() => window.__osab!.state().view.at)) await page.keyboard.press("PageDown");
  for (const [key, list] of groups) {
    const floors = list.filter((a) => centre(a)[2] === 0);
    if (floors.length) await assignByClicking(page, floors.map(centre), "Area Property Modifiers", AREA_LABELS, JSON.parse(key), floors.length);
  }
  await elevation(page, "X-Z");
  while ((await page.evaluate(() => window.__osab!.state().view.at)) < 20) await page.keyboard.press("PageUp");
  for (const [key, list] of groups) {
    const walls = list.filter((a) => centre(a)[2] !== 0);
    if (walls.length) await assignByClicking(page, walls.map(centre), "Area Property Modifiers", AREA_LABELS, JSON.parse(key), walls.length);
  }

  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(stripModifiers(m.area_sections)).toEqual(stripModifiers(model.area_sections));
  expect(stripModifiers(m.areas)).toEqual(stripModifiers(model.areas));

  // The patch test's distorted elements are on purpose; element shapes get no message, so the run starts.
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b45_area_modifiers")).toBeGreaterThan(0);
});
