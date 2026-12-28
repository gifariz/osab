// The Assign menu: Joint, Frame and Area Assignments submenus, then the loads, then the
// assignments the kinds share; Floor / Beam Cracking sets floors and beams in one step.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("Assign: Joint, Frame and Area Assignments submenus, the loads, the shared items; Floor / Beam Cracking", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "assign.json"),
    {
      materials: [{ id: "C", E: 25e6, nu: 0.2, fc: 30000, type: "concrete" }],
      sections: [{ id: "B", A: 0.12, I22: 1e-3, I33: 3e-3, J: 1e-3, depth: 0.5, width: 0.3 }],
      area_sections: [{ id: "SL", type: "shell-thin", material: "C", thickness: 0.2 }],
      nodes: [{ id: "1", z: 3 }, { id: "2", x: 6, z: 3 }, { id: "3", x: 6, y: 6, z: 3 }, { id: "4", y: 6, z: 3 }],
      frames: [{ id: "B1", type: "frame", nodes: ["1", "2"], material: "C", section: "B" }],
      areas: [{ id: "F1", nodes: ["1", "2", "3", "4"], section: "SL" }],
    },
  );
  await page.locator(".menubar").getByRole("button", { name: "Assign", exact: true }).click();
  const items = (await page.getByRole("menuitem").allTextContents()).map((s) => s.replace(/▸\s*$/, "").trim());
  expect(items).toEqual([
    "Joint Assignments",
    "Frame Assignments",
    "Area Assignments",
    "Joint Loads…",
    "Frame Loads…",
    "Area Loads…",
    "Diaphragm…",
    "Include Joint/Frame in Floor Meshing…",
    "Floor / Beam Cracking…",
    "Pier Label…",
    "Spandrel Label…",
  ]);
  const sub = async (name: string) => {
    await page.locator(".menubar").getByRole("menuitem", { name, exact: true }).hover();
    return (await page.getByRole("menu", { name }).getByRole("menuitem").allTextContents()).map((s) => s.trim());
  };
  expect(await sub("Joint Assignments")).toEqual(["Joint Restraints…", "Joint Springs…", "Joint Masses…", "Special Joint…"]);
  expect(await sub("Frame Assignments")).toEqual(["Frame Section / Type…", "Frame Property Modifiers…", "Frame Releases…", "Frame Hinges…", "Frame End Length Offsets…", "Frame Output Stations…", "Frame Insertion Point…", "Frame Line Springs…"]);
  expect(await sub("Area Assignments")).toEqual(["Area Section / Local Axes…", "Area Property Modifiers…", "Area Hinges…", "Area Insertion Point…", "Area Springs…", "Area Load Set…", "Area Mesh Options…"]);
  await page.locator(".menubar").getByRole("button", { name: "Assign", exact: true }).click(); // closes it

  // Floor / Beam Cracking: a new floor and beam are not considered; both considered at once, one undo step.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "F1" }, { kind: "frame", id: "B1" }], "replace"));
  await menu(page, "Assign", "Floor / Beam Cracking");
  const dlg = page.getByRole("dialog", { name: /Floor \/ Beam Cracking/ });
  await expect(dlg.getByLabel("Consider in cracked load cases")).not.toBeChecked();
  await dlg.getByLabel("Consider in cracked load cases").check();
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  const cracking = () => page.evaluate(() => { const m = window.__osab!.state().model; return [m.areas[0].cracking, m.frames[0].cracking]; });
  expect(await cracking()).toEqual([true, true]);
  await page.keyboard.press("Control+z");
  expect(await cracking()).toEqual([undefined, undefined]);
});
