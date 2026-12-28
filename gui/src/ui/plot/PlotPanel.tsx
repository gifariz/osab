// The one plot panel: x against y, several curves,
// a cursor at a point's index (a saved step, the same along every curve of a case). Used by the pushover curve,
// a case's histories and a link law's preview; later time histories and hinge loops. SVG, no chart library.

import { useRef } from "react";

import { t } from "../../i18n";
import { fmt } from "../../units/numbers";
import { curvesText, linear, logTicks, nearest, pathOf, rangeOf, thin, ticks, type Point } from "./scale";

export interface Curve {
  label: string;
  points: Point[];
  dashed?: boolean;
}

export interface PlotProps {
  curves: Curve[];
  /** The axes' titles, with their units. */
  x: string;
  y: string;
  /** The cursor: a point's index along the curves; absent or null: none. */
  cursor?: number | null;
  /** Optional label for the cursor position (e.g. a stage label), shown before the coordinates in the readout. */
  cursorLabel?: string | null;
  /** Called with the nearest point's index when the plot is clicked or dragged on, or an arrow key moves the cursor. */
  onCursor?(i: number): void;
  /** Points drawn as dots (by index): the saved steps that have values to show. */
  marks?: number[];
  /** The plot's name for screen readers and tests. */
  label: string;
  /** The horizontal axis in log (periods of a spectrum): points at 0 or less are left out. */
  logX?: boolean;
  /** Size of the drawing in its own units (it scales to the panel's width). */
  width?: number;
  height?: number;
}

const M = { left: 62, right: 14, top: 12, bottom: 40 };

export function PlotPanel(props: PlotProps) {
  const { curves, cursor, onCursor, marks } = props;
  const W = props.width ?? 480;
  const H = props.height ?? 300;
  const svg = useRef<SVGSVGElement>(null);
  // The points as drawn: x in log10 for a log axis (the readout and the copied values keep the true x).
  const drawn = (p: Point[]): Point[] => (props.logX ? p.map(([x, y]) => [x > 0 ? Math.log10(x) : NaN, y]) : p);
  const pts = curves.map((c) => drawn(c.points));
  const lt = props.logX ? logTicks(rangeOf(pts, 0, false)) : null;
  const xt = lt ? { range: lt.range, ticks: lt.ticks.map((x) => x.at) } : ticks(rangeOf(pts, 0));
  const yt = ticks(rangeOf(pts, 1));
  const sx = linear(xt.range, M.left, W - M.right);
  const sy = linear(yt.range, H - M.bottom, M.top);
  const longest = Math.max(0, ...pts.map((p) => p.length));
  const at = cursor !== undefined && cursor !== null && cursor >= 0 && cursor < longest ? cursor : null;

  const pick = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!onCursor || !svg.current) return;
    const box = svg.current.getBoundingClientRect();
    const px = ((e.clientX - box.left) / (box.width || 1)) * W;
    const py = ((e.clientY - box.top) / (box.height || 1)) * H;
    const i = nearest(pts, sx, sy, px, py);
    if (i !== null) onCursor(i);
  };
  const key = (e: React.KeyboardEvent) => {
    if (!onCursor || !longest) return;
    const step = e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : e.key === "Home" ? -Infinity : e.key === "End" ? Infinity : 0;
    if (!step) return;
    e.preventDefault();
    onCursor(Math.min(longest - 1, Math.max(0, (at ?? (step > 0 ? -1 : longest)) + step)));
  };
  const copy = () => void navigator.clipboard?.writeText(curvesText(curves, props.x, props.y)).catch(() => undefined);
  const cursorX = at !== null ? pts.map((p) => p[at]).find((p) => p && Number.isFinite(p[0]))?.[0] : undefined;

  return (
    <div className="plot">
      <svg
        ref={svg}
        role="img"
        aria-label={props.label}
        viewBox={`0 0 ${W} ${H}`}
        tabIndex={onCursor ? 0 : undefined}
        onPointerDown={(e) => {
          try {
            (e.target as Element).setPointerCapture?.(e.pointerId);
          } catch {
            // No capture (a pointer the page does not know): the click still moves the cursor.
          }
          pick(e);
        }}
        onPointerMove={(e) => e.buttons & 1 && pick(e)}
        onKeyDown={key}
      >
        {xt.ticks.map((v, i) => (
          <g key={`x${v}`} className="tick">
            <line className="grid" x1={sx(v)} x2={sx(v)} y1={M.top} y2={H - M.bottom} />
            <text x={sx(v)} y={H - M.bottom + 14} textAnchor="middle">
              {fmt(lt ? lt.ticks[i].value : v)}
            </text>
          </g>
        ))}
        {yt.ticks.map((v) => (
          <g key={`y${v}`} className="tick">
            <line className="grid" x1={M.left} x2={W - M.right} y1={sy(v)} y2={sy(v)} />
            <text x={M.left - 5} y={sy(v) + 4} textAnchor="end">
              {fmt(v)}
            </text>
          </g>
        ))}
        {!props.logX && <line className="axis" x1={sx(0)} x2={sx(0)} y1={M.top} y2={H - M.bottom} />}
        <line className="axis" x1={M.left} x2={W - M.right} y1={sy(0)} y2={sy(0)} />
        <text className="axis-title" x={(M.left + W - M.right) / 2} y={H - 6} textAnchor="middle">
          {props.x}
        </text>
        <text className="axis-title" x={12} y={(M.top + H - M.bottom) / 2} textAnchor="middle" transform={`rotate(-90 12 ${(M.top + H - M.bottom) / 2})`}>
          {props.y}
        </text>
        {curves.map((c, k) => (
          <g key={k} className={`series s${k % 4}`}>
            <path className={c.dashed ? "curve dashed" : "curve"} d={pathOf(thin(pts[k], sx), sx, sy)} />
            {(marks ?? []).map((i) => {
              const p = pts[k][i];
              return p && Number.isFinite(p[0]) && Number.isFinite(p[1]) ? <circle key={i} className="mark" cx={sx(p[0])} cy={sy(p[1])} r={2} /> : null;
            })}
            {at !== null && pts[k][at] && Number.isFinite(pts[k][at][0]) && Number.isFinite(pts[k][at][1]) && <circle className="at" cx={sx(pts[k][at][0])} cy={sy(pts[k][at][1])} r={4} />}
          </g>
        ))}
        {cursorX !== undefined && <line className="cursor" x1={sx(cursorX)} x2={sx(cursorX)} y1={M.top} y2={H - M.bottom} />}
      </svg>
      <div className="plot-foot">
        {curves.length > 1 && (
          <ul className="plot-legend">
            {curves.map((c, k) => (
              <li key={k} className={`series s${k % 4}`}>
                <svg width="18" height="8" aria-hidden="true">
                  <line className={c.dashed ? "curve dashed" : "curve"} x1="0" x2="18" y1="4" y2="4" />
                </svg>
                {c.label}
              </li>
            ))}
          </ul>
        )}
        {at !== null && (
          <p className="plot-readout" aria-live="polite">
            {props.cursorLabel ? `${props.cursorLabel} — ` : ""}
            {curves
              .filter((c) => c.points[at])
              .map((c) => `${curves.length > 1 ? `${c.label}: ` : ""}${fmt(c.points[at][0])}, ${fmt(c.points[at][1])}`)
              .join("; ")}
          </p>
        )}
        {!curves.some((c) => c.points.length) && <p className="hint">{t("plot.empty")}</p>}
        <button className="plot-copy" onClick={copy} disabled={!curves.some((c) => c.points.length)}>
          {t("plot.copy")}
        </button>
      </div>
    </div>
  );
}
