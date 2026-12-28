import { readFileSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { workbook } from "../src/ui/tables/xlsx";
import { readWorkbook } from "../src/ui/tables/xlsxRead";
import { menu, openApp } from "./helpers";

/** A zip whose two workbook parts claim to be deflated and hold bytes that cannot be unpacked. */
function spoiledWorkbook(): Buffer {
  const locals: Buffer[] = [];
  const central: Buffer[] = [];
  let at = 0;
  for (const part of ["xl/workbook.xml", "xl/_rels/workbook.xml.rels"]) {
    const name = Buffer.from(part);
    const data = Buffer.alloc(40, 0xff);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(8, 8);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(100, 22);
    local.writeUInt16LE(name.length, 26);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(8, 10);
    entry.writeUInt32LE(data.length, 20);
    entry.writeUInt32LE(100, 24);
    entry.writeUInt16LE(name.length, 28);
    entry.writeUInt32LE(at, 42);
    locals.push(local, name, data);
    central.push(entry, name);
    at += 30 + name.length + data.length;
  }
  const size = central.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(2, 8);
  end.writeUInt16LE(2, 10);
  end.writeUInt32LE(size, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...locals, ...central, end]);
}

function portalModel() {
  return {
    version: 5,
    title: "Table Edit Portal",
    dimension: "3D",
    units: { force: "kN", length: "m" },
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
      { id: "3", x: 5, y: 0, z: 3 },
      { id: "4", x: 5, y: 0, z: 0 },
    ],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "4", fix: "fixed" },
    ],
    springs: [],
    materials: [{ id: "STEEL", type: "steel", E: 200e6, nu: 0.3, weight: 77 }],
    sections: [{ id: "GEN1", A: 0.01, I33: 1e-4, I22: 2e-5, J: 1e-6 }],
    frames: [
      { id: "M1", type: "frame", nodes: ["1", "2"], section: "GEN1", material: "STEEL" },
      { id: "M2", type: "frame", nodes: ["2", "3"], section: "GEN1", material: "STEEL" },
      { id: "M3", type: "frame", nodes: ["4", "3"], section: "GEN1", material: "STEEL" },
    ],
    links: [],
    area_sections: [],
    areas: [],
    load_patterns: [
      { id: "DEAD", type: "dead", self_weight: 0, node_loads: [{ node: "2", fx: 20 }], frame_loads: [], area_loads: [] },
    ],
    load_cases: [{ id: "DEAD", type: "linear_static", loads: [{ pattern: "DEAD", factor: 1 }] }],
  };
}

test("edit joint and section in Tables, reject invalid row, run analysis, and undo", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "portal.osab.json"), portalModel());

  // Open Display > Tables… and select Joints and Frame Sections
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await expect(choose).toBeVisible();
  await choose.getByLabel("Joints", { exact: true }).check();
  await choose.getByLabel("Frame Sections", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();

  const dlg = page.getByRole("dialog", { name: "Tables" });
  await expect(dlg).toBeVisible();

  // 1. Edit a joint coordinate (joint "3": x 5 -> 6)
  await dlg.getByRole("button", { name: "Joints", exact: true }).click();
  await dlg.getByTestId("tbl-edit-btn").click();
  const xCell = dlg.locator('td[data-row-id="3"][data-field="x"]');
  await xCell.dblclick();
  const xInput = xCell.locator("input.cell-editor");
  await xInput.fill("6");
  await xInput.press("Enter");
  await dlg.getByTestId("tbl-apply").click();

  const xAfter = await page.evaluate(() => window.__osab!.state().model.nodes.find((n) => n.id === "3")?.x);
  expect(xAfter).toBeCloseTo(6, 6);

  // 2. Edit a frame section: first try an invalid negative A, verify error bar & unchanged model
  await dlg.getByRole("button", { name: "Frame Sections", exact: true }).click();
  await dlg.getByTestId("tbl-edit-btn").click();
  const aCell = dlg.locator('td[data-row-id="GEN1"][data-field="A"]');
  const origA = await page.evaluate(() => window.__osab!.state().model.sections.find((s) => s.id === "GEN1")!.A);
  await aCell.dblclick();
  await aCell.locator("input.cell-editor").fill("-10");
  await aCell.locator("input.cell-editor").press("Enter");
  await dlg.getByTestId("tbl-apply").click();

  await expect(dlg.getByTestId("tbl-errors")).toBeVisible();
  const aStill = await page.evaluate(() => window.__osab!.state().model.sections.find((s) => s.id === "GEN1")!.A);
  expect(aStill).toBeCloseTo(origA, 9);

  // Fix A to a valid positive value (200 cm² = 0.02 m² in SI) and Apply
  await aCell.dblclick();
  const aInput = aCell.locator("input.cell-editor");
  await aInput.fill("200");
  await aInput.press("Enter");
  await dlg.getByTestId("tbl-apply").click();

  const aUpdated = await page.evaluate(() => window.__osab!.state().model.sections.find((s) => s.id === "GEN1")!.A);
  expect(aUpdated).toBeCloseTo(0.02, 6);

  // Close Tables dialog and run analysis
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await page.keyboard.press("F5");
  await expect
    .poll(async () => page.evaluate(() => !!window.__osab!.state().results), { timeout: 20_000 })
    .toBe(true);

  // Undo the section table edit in one step
  await page.keyboard.press("Control+z");
  const aUndone = await page.evaluate(() => window.__osab!.state().model.sections.find((s) => s.id === "GEN1")!.A);
  expect(aUndone).toBeCloseTo(origA, 9);
});

test("paste TSV block in Tables adds new row past the end and applies", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "portal.osab.json"), portalModel());

  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Joints", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();

  const dlg = page.getByRole("dialog", { name: "Tables" });
  await dlg.getByTestId("tbl-edit-btn").click();
  // Select joint "4" name cell (last row, col 0) and paste a TSV block with headings that updates "4" and adds "5"
  await dlg.locator('td[data-row-id="4"][data-field="name"]').click();
  await dlg.locator(".table-wrap").evaluate((el) => {
    const dt = new DataTransfer();
    dt.setData("text/plain", "Joint\tX (m)\tY (m)\tZ (m)\n4\t6.5\t0\t0\n5\t8.5\t0\t3\n");
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await dlg.getByTestId("tbl-apply").click();

  const nodes = await page.evaluate(() => window.__osab!.state().model.nodes.map((n) => ({ id: n.id, x: n.x, z: n.z })));
  expect(nodes.find((n) => n.id === "4")?.x).toBeCloseTo(6.5, 6);
  expect(nodes.find((n) => n.id === "5")).toMatchObject({ id: "5", x: 8.5, z: 3 });
});

test("export Excel, change one cell in the file, import and apply", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "portal.osab.json"), portalModel());

  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Joints", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();

  const dlg = page.getByRole("dialog", { name: "Tables" });
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    dlg.getByTestId("tbl-export-excel-btn").click(),
  ]);
  const dlPath = await download.path();
  expect(dlPath).toBeTruthy();
  const exported = new Uint8Array(readFileSync(dlPath!));

  const parsed = await readWorkbook(exported);
  expect(parsed.ok).toBe(true);
  if (!parsed.ok) return;
  const jointsSheet = parsed.sheets[0];
  // Rows: 0 = TABLE: Joints, 1 = headers, 2 = units, 3.. = data rows (Joint 3 is row index 5)
  const row3 = jointsSheet.rows.find((r) => String(r[0]) === "3");
  expect(row3).toBeTruthy();
  row3![1] = 7.5; // Change joint "3" X from 5 to 7.5

  const modifiedBytes = workbook([{ name: jointsSheet.name, boldRows: 3, rows: jointsSheet.rows }]);
  await dlg.getByTestId("tbl-import-file").setInputFiles({
    name: "edited.xlsx",
    mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    buffer: Buffer.from(modifiedBytes),
  });

  await expect(dlg.getByTestId("tbl-import-panel")).toBeVisible();
  await expect(dlg.getByTestId("tbl-import-summary")).toContainText("Joints");
  await dlg.getByTestId("tbl-import-apply").click();

  const xAfter = await page.evaluate(() => window.__osab!.state().model.nodes.find((n) => n.id === "3")?.x);
  expect(xAfter).toBeCloseTo(7.5, 6);

  // Close Tables dialog and verify one undo reverts the Excel import
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await page.keyboard.press("Control+z");
  const xUndone = await page.evaluate(() => window.__osab!.state().model.nodes.find((n) => n.id === "3")?.x);
  expect(xUndone).toBeCloseTo(5, 6);
});

test("a joint added outside while the table is edited stays when the edit is applied", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "portal.osab.json"), portalModel());
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Joints", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();
  const dlg = page.getByRole("dialog", { name: "Tables" });
  await dlg.getByTestId("tbl-edit-btn").click();
  const editX = async (value: string) => {
    const cell = dlg.locator('td[data-row-id="3"][data-field="x"]');
    await cell.dblclick();
    await cell.locator("input.cell-editor").fill(value);
    await cell.locator("input.cell-editor").press("Enter");
  };
  await editX("6");

  // The question to reload the table is declined.
  const asked = page.waitForEvent("dialog").then((d) => d.dismiss());
  await page.evaluate(() => {
    window.__osab!.state().edit((m) => ({ ...m, nodes: [...m.nodes, { id: "5", x: 9, y: 0, z: 0 }] }));
  });
  await asked;
  await dlg.getByTestId("tbl-apply").click();
  const nodes = await page.evaluate(() => window.__osab!.state().model.nodes.map((n) => n.x));
  expect(nodes).toEqual([0, 0, 6, 5, 9]);
});

test("a first restraint in an empty table; a frame moved onto another is refused with the drawing's message", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open({ ...m, supports: [] }, "portal.osab.json"), portalModel());
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Joint Restraints", { exact: true }).check();
  await choose.getByLabel("Frames", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();
  const dlg = page.getByRole("dialog", { name: "Tables" });

  await dlg.getByRole("button", { name: "Joint Restraints", exact: true }).click();
  await dlg.getByTestId("tbl-edit-btn").click();
  await dlg.getByTestId("tbl-add-row").click();
  await dlg.locator('td[data-field="node"]').click();
  await dlg.locator(".table-wrap").evaluate((el) => {
    const dt = new DataTransfer();
    dt.setData("text/plain", "1\tYes\tYes\tYes\n");
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await dlg.getByTestId("tbl-apply").click();
  await expect(dlg.getByTestId("table-restraints").locator("tbody tr")).toHaveCount(1);
  expect(await page.evaluate(() => window.__osab!.state().model.supports.map((x) => x.node))).toEqual(["1"]);

  await dlg.getByRole("button", { name: "Frames", exact: true }).click();
  await dlg.getByTestId("tbl-edit-btn").click();
  await dlg.locator('td[data-row-id="M3"][data-field="i"]').click();
  await dlg.locator(".table-wrap").evaluate((el) => {
    const dt = new DataTransfer();
    dt.setData("text/plain", "2\n");
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await dlg.getByTestId("tbl-apply").click();
  await expect(dlg.getByTestId("tbl-errors")).toContainText("A member already joins these joints.");
  expect(await page.evaluate(() => window.__osab!.state().model.frames.map((x) => x.nodes.join()))).toEqual(["1,2", "2,3", "4,3"]);
});

test("a damaged Excel file is refused with one message in the app's language", async ({ page }) => {
  const failures: string[] = [];
  page.on("pageerror", (e) => failures.push(String(e)));
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "portal.osab.json"), portalModel());
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Joints", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();
  const dlg = page.getByRole("dialog", { name: "Tables" });

  // A workbook as spreadsheet programs write it (packed), its first part's bytes spoiled.
  await dlg.getByTestId("tbl-import-file").setInputFiles({ name: "broken.xlsx", mimeType: "application/octet-stream", buffer: spoiledWorkbook() });
  await expect(dlg.getByTestId("tbl-import-error")).toContainText("The Excel file is damaged: its part xl/workbook.xml cannot be read.");
  await expect(dlg.getByTestId("tbl-import-apply")).toBeDisabled();
  expect(failures).toEqual([]);
});

test("Frame Loads: a load over a part of a 6 m frame shows its distances, takes new ones and is undone", async ({ page }) => {
  const part = { type: "uniform", frame: "M2", dir: "Z", w: -5, from: 0, to: 3 };
  const point = { type: "point", frame: "M2", dir: "Z", p: -9, at: 4.5 };
  const m = portalModel();
  const nodes = m.nodes.map((n) => (n.x === 5 ? { ...n, x: 6 } : n));
  const load_patterns = [{ ...m.load_patterns[0], frame_loads: [part, point] }];
  const loads = () => page.evaluate(() => window.__osab!.state().model.load_patterns[0].frame_loads);
  await openApp(page);
  await page.evaluate((x) => window.__osab!.open(x, "portal.osab.json"), { ...m, nodes, load_patterns });
  await menu(page, "Display", "Tables");
  const choose = page.getByRole("dialog", { name: "Choose Tables" });
  await choose.getByLabel("Frame Loads", { exact: true }).check();
  await choose.getByRole("button", { name: "OK" }).click();
  const dlg = page.getByRole("dialog", { name: "Tables" });
  await expect(dlg.getByRole("columnheader", { name: "From (m)" })).toBeVisible();
  await dlg.getByTestId("tbl-edit-btn").click();
  const cell = (row: number, field: string) => dlg.locator(`td[data-field="${field}"]`).nth(row);
  const type = async (row: number, field: string, text: string) => {
    await cell(row, field).dblclick();
    await cell(row, field).locator("input.cell-editor").fill(text);
    await cell(row, field).locator("input.cell-editor").press("Enter");
  };
  await expect(cell(0, "to")).toHaveText("3");
  await expect(cell(1, "from")).toHaveText("4.5");

  await type(0, "to", "6.5");
  await dlg.getByTestId("tbl-apply").click();
  await expect(dlg.getByTestId("tbl-errors")).toContainText("Must lie on frame M2: a distance from end i of 0 to 6 m.");
  expect(await loads()).toEqual([part, point]);

  await type(0, "to", "1");
  await type(1, "p", "-12");
  await dlg.getByTestId("tbl-apply").click();
  await expect.poll(loads).toEqual([{ type: "uniform", frame: "M2", dir: "Z", w: -5, to: 1 }, { ...point, p: -12 }]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await page.keyboard.press("Control+z");
  await expect.poll(loads).toEqual([part, point]);
});
