// @vitest-environment happy-dom
import { createElement } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";

import { t } from "../../../i18n";
import { unitFormat } from "../../../units/format";
import { GridTables, type LineRow } from "./GridTables";

it("starts general lines at the same six-metre offsets as the X and Y lines in feet", () => {
  const U = unitFormat("US");
  const line: LineRow = { label: "A", value: "0", bubble: "end", visible: true };
  const setSys = vi.fn();
  const host = document.createElement("div");
  const root = createRoot(host);
  try {
    flushSync(() => root.render(createElement(GridTables, {
      sys: { xs: [line], ys: [{ ...line, label: "1" }], general: [] },
      setSys, U, dist: U.label("distance"), spacing: false,
      ordinates: (rows) => rows.map((r) => U.read(r.value, "distance")),
      spacingOrdinate: () => null, setError: vi.fn(),
    })));
    const buttons = Array.from(host.querySelectorAll("button"));
    for (const key of ["sg.addX", "sg.addY", "sg.addGeneral"] as const) {
      buttons.find((button) => button.textContent === t(key))!.click();
    }
    const six = U.show(6, "distance");
    expect(setSys.mock.calls[0][0].xs[1].value).toBe(six);
    expect(setSys.mock.calls[1][0].ys[1].value).toBe(six);
    expect(setSys.mock.calls[2][0].general[0]).toMatchObject({ x1: "0", y1: "0", x2: six, y2: six });
  } finally {
    root.unmount();
  }
});
