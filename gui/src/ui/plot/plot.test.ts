// @vitest-environment happy-dom
// The plot panel: its arithmetic (ranges with zero, nice ticks, pixels and
// back, the nearest point, broken lines, copied text) and the panel drawn: curves, legend, cursor and readout,
// the cursor moved by a click and by the arrow keys.

import { createElement } from "react";
import { flushSync } from "react-dom";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { t } from "../../i18n";
import { fmt } from "../../units/numbers";
import { PlotPanel, type PlotProps } from "./PlotPanel";
import { curvesText, linear, logTicks, nearest, niceStep, pathOf, rangeOf, thin, ticks, type Point } from "./scale";

describe("the plot's arithmetic", () => {
  it("ranges take in zero and every curve, and give equal or no values a range of their own", () => {
    expect(rangeOf([[[1, 5], [3, 8]], [[2, -1]]], 0)).toEqual({ min: 0, max: 3 });
    expect(rangeOf([[[1, 5], [3, 8]], [[2, -1]]], 1)).toEqual({ min: -1, max: 8 });
    expect(rangeOf([], 1)).toEqual({ min: -1, max: 1 });
    expect(rangeOf([[[0, 0]]], 0)).toEqual({ min: -1, max: 1 });
    // Rows that are not numbers are left out.
    expect(rangeOf([[[NaN, 4], [2, Infinity], [1, 2]]], 1)).toEqual({ min: 0, max: 2 });
  });

  it("ticks are 1, 2 or 5 times a power of ten, the range widened to them, without binary noise", () => {
    expect(niceStep(10)).toBe(2);
    expect(niceStep(0.37)).toBe(0.05);
    expect(niceStep(7300)).toBe(1000);
    expect(niceStep(0)).toBe(1);
    expect(ticks({ min: 0, max: 0.37 }).ticks).toEqual([0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4]);
    const t1 = ticks({ min: -130, max: 980 });
    expect(t1.ticks).toEqual([-200, 0, 200, 400, 600, 800, 1000]);
    expect(t1.range).toEqual({ min: -200, max: 1000 });
    expect(ticks({ min: 0, max: 1 }).ticks).toEqual([0, 0.2, 0.4, 0.6, 0.8, 1]);
  });

  it("maps data to pixels both ways (y upwards) and finds the nearest point's index", () => {
    const sx = linear({ min: 0, max: 10 }, 50, 450);
    const sy = linear({ min: 0, max: 100 }, 260, 10);
    expect(sx(5)).toBe(250);
    expect(sy(100)).toBe(10);
    expect(sx.invert(250)).toBe(5);
    expect(sy.invert(135)).toBe(50);
    const a: Point[] = [[0, 0], [2, 40], [4, 70], [8, 90]];
    expect(nearest([a], sx, sy, sx(3.9), sy(65))).toBe(2);
    expect(nearest([a, [[0, 0], [9.9, 0]]], sx, sy, sx(10), sy(1))).toBe(1);
    expect(nearest([[[NaN, 1]]], sx, sy, 0, 0)).toBeNull();
  });

  it("draws a missing point as a break in the line and copies curves as tab-separated rows", () => {
    const s = linear({ min: 0, max: 1 }, 0, 100);
    expect(pathOf([[0, 0], [0.5, 0.5], [NaN, 1], [1, 1]], s, s)).toBe("M0 0L50 50M100 100");
    expect(curvesText([{ label: "A", points: [[0, 0], [1, 2]] }, { label: "B", points: [[3, 4]] }], "x (m)", "y (kN)")).toBe("A\nx (m)\ty (kN)\n0\t0\n1\t2\n\nB\nx (m)\ty (kN)\n3\t4");
  });
});

describe("thinning (what is drawn of a long curve)", () => {
  // A history of 12,000 rows: a 1 Hz sine sampled at 0.005 s over 60 s, drawn 400 units wide (800 columns).
  const rows: Point[] = Array.from({ length: 12001 }, (_, i) => [i * 0.005, Math.sin(2 * Math.PI * i * 0.005) * (1 + (i % 7) * 1e-3)]);
  const sx = linear({ min: 0, max: 60 }, 0, 400);

  it("keeps at most four points per column, in their order, with every column's lowest and highest", () => {
    const t = thin(rows, sx);
    expect(t.length).toBeLessThanOrEqual(4 * 800 + 4);
    expect(t.length).toBeLessThan(rows.length / 3);
    // In order, and every point a true row.
    for (let i = 1; i < t.length; i++) expect(t[i][0]).toBeGreaterThanOrEqual(t[i - 1][0]);
    const all = new Set(rows.map((p) => p.join()));
    expect(t.every((p) => all.has(p.join()))).toBe(true);
    // Each column's extremes survive, so the drawn curve reaches every peak.
    const col = (p: Point) => Math.floor(sx(p[0]) * 2);
    const ext = new Map<number, [number, number]>();
    for (const p of rows) {
      const [lo, hi] = ext.get(col(p)) ?? [Infinity, -Infinity];
      ext.set(col(p), [Math.min(lo, p[1]), Math.max(hi, p[1])]);
    }
    for (const [c, [lo, hi]] of ext) {
      const ys = t.filter((p) => col(p) === c).map((p) => p[1]);
      expect(Math.min(...ys)).toBe(lo);
      expect(Math.max(...ys)).toBe(hi);
    }
    expect(Math.max(...t.map((p) => p[1]))).toBe(Math.max(...rows.map((p) => p[1])));
  });

  it("keeps a short curve, a loop going back in x and a missing point as they are", () => {
    const short: Point[] = [[0, 0], [10, 5], [20, 3]];
    expect(thin(short, sx)).toEqual(short);
    // A hysteresis loop: out and back over the same columns; both passes are kept.
    const loop: Point[] = [...Array.from({ length: 200 }, (_, i) => [i * 0.1, i * 0.05] as Point), ...Array.from({ length: 200 }, (_, i) => [(199 - i) * 0.1, (199 - i) * 0.05 - 3] as Point)];
    const t = thin(loop, sx);
    expect(t[0]).toEqual(loop[0]);
    expect(t[t.length - 1]).toEqual(loop[loop.length - 1]);
    expect(t.some((p) => p[1] < -2)).toBe(true);
    const broken: Point[] = [[0, 0], [0.001, 1], [NaN, 0], [0.002, 2]];
    expect(thin(broken, sx).map((p) => Number.isNaN(p[0]))).toEqual([false, false, true, false]);
  });
});

describe("the plot panel", () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    root = createRoot(host);
  });
  afterEach(() => {
    root.unmount();
    host.remove();
  });
  const draw = (p: Partial<PlotProps>) =>
    flushSync(() =>
      root.render(
        createElement(PlotPanel, {
          label: "Pushover",
          x: "UX (mm)",
          y: "FX (kN)",
          curves: [
            { label: "PUSH-X", points: [[0, 0], [10, 400], [20, 600], [40, 650]] },
            { label: "PUSH-Y", points: [[0, 0], [12, 300], [30, 500]], dashed: true },
          ],
          ...p,
        }),
      ),
    );

  it("draws every curve, a legend for several, ticks and the axes' titles", () => {
    draw({});
    expect(host.querySelector("svg[aria-label=Pushover]")).not.toBeNull();
    const paths = host.querySelectorAll("svg[role=img] path.curve");
    expect(paths).toHaveLength(2);
    expect(paths[1].getAttribute("class")).toContain("dashed");
    expect([...host.querySelectorAll(".plot-legend li")].map((x) => x.textContent)).toEqual(["PUSH-X", "PUSH-Y"]);
    expect(host.textContent).toContain("UX (mm)");
    expect(host.textContent).toContain("FX (kN)");
    expect([...host.querySelectorAll(".tick text")].map((x) => x.textContent)).toContain("600");
    // One curve: no legend.
    draw({ curves: [{ label: "A", points: [[0, 0], [1, 1]] }] });
    expect(host.querySelector(".plot-legend")).toBeNull();
  });

  it("shows the cursor's values and moves it by the arrow keys within the steps", () => {
    let at: number | null = 2;
    const go = (i: number) => {
      at = i;
      draw({ cursor: at, onCursor: go });
    };
    draw({ cursor: at, onCursor: go });
    expect(host.querySelector(".plot-readout")!.textContent).toBe("PUSH-X: 20, 600; PUSH-Y: 30, 500");
    expect(host.querySelectorAll("circle.at")).toHaveLength(2);
    const svg = host.querySelector("svg[role=img]")!;
    flushSync(() => svg.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    expect(at).toBe(3);
    flushSync(() => svg.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    expect(at).toBe(3);
    flushSync(() => svg.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true })));
    expect(at).toBe(0);
    expect(host.querySelector(".plot-readout")!.textContent).toBe("PUSH-X: 0, 0; PUSH-Y: 0, 0");
  });

  it("draws a long curve thinned, but the cursor and the readout read its true rows", () => {
    const rows: Point[] = Array.from({ length: 12001 }, (_, i) => [i * 0.005, Math.sin(i * 0.031)]);
    let at: number | null = 7777;
    draw({ curves: [{ label: "H", points: rows }], cursor: at, onCursor: (i) => (at = i) });
    const d = host.querySelector("svg[role=img] path.curve")!.getAttribute("d")!;
    expect((d.match(/[ML]/g) ?? []).length).toBeLessThan(4000);
    expect(host.querySelector(".plot-readout")!.textContent).toBe(`${fmt(rows[7777][0])}, ${fmt(rows[7777][1])}`);
    const svg = host.querySelector("svg[role=img]")!;
    flushSync(() => svg.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    expect(at).toBe(7778);
  });

  it("draws periods on a log axis: decades labelled, the cursor's readout in true periods", () => {
    expect(logTicks({ min: -2, max: 1 }).ticks.map((x) => x.value)).toEqual([0.01, 0.1, 1, 10]);
    expect(logTicks({ min: -0.5, max: 0.4 }).ticks.map((x) => x.value)).toEqual([0.1, 0.2, 0.5, 1, 2, 5, 10]);
    const spectrum: Point[] = [[0, 9], [0.01, 1], [0.1, 2.5], [1, 1], [10, 0.1]];
    draw({ curves: [{ label: "S", points: spectrum }], logX: true, cursor: 3 });
    expect([...host.querySelectorAll(".tick text")].map((x) => x.textContent)).toContain("0.01");
    expect(host.querySelector(".plot-readout")!.textContent).toBe("1, 1");
    // The point at period 0 is left out of the drawn line.
    expect((host.querySelector("svg[role=img] path.curve")!.getAttribute("d")!.match(/M/g) ?? []).length).toBe(1);
  });

  it("moves the cursor to the point nearest a click", () => {
    let at: number | null = null;
    draw({ cursor: null, onCursor: (i) => (at = i) });
    const svg = host.querySelector("svg[role=img]")! as SVGSVGElement;
    svg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 480, height: 300, right: 480, bottom: 300, x: 0, y: 0, toJSON: () => ({}) });
    // Pixels of the point (10, 400) of PUSH-X: the axes run 0..40 over 62..466 and 0..700 over 260..12.
    const px = 62 + (10 / 40) * (466 - 62);
    const py = 260 - (400 / 700) * (260 - 12);
    flushSync(() => svg.dispatchEvent(new PointerEvent("pointerdown", { clientX: px + 2, clientY: py - 3, bubbles: true })));
    expect(at).toBe(1);
  });

  it("says when there is nothing to draw", () => {
    draw({ curves: [] });
    expect(host.textContent).toContain(t("plot.empty"));
    expect(host.querySelector<HTMLButtonElement>(".plot-copy")!.disabled).toBe(true);
  });
});
