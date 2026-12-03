import { t } from "../../../i18n";
import type { LineRow } from "./GridTables";

/** A small plan of the grid: X lines across, Y lines along, bubbles at their ends, hidden lines dashed. */
export function GridPreview({
  xs,
  ys,
  ordinates,
}: {
  xs: LineRow[];
  ys: LineRow[];
  ordinates(rows: LineRow[]): (number | null)[];
}) {
  const ox = ordinates(xs);
  const oy = ordinates(ys);
  const vx = ox.filter((v): v is number => v !== null);
  const vy = oy.filter((v): v is number => v !== null);
  const size = 170;
  const pad = 22;
  const span = Math.max(
    vx.length ? Math.max(...vx) - Math.min(...vx) : 0,
    vy.length ? Math.max(...vy) - Math.min(...vy) : 0,
    1e-9,
  );
  const k = (size - 2 * pad) / span;
  const x0 = vx.length ? Math.min(...vx) : 0;
  const y0 = vy.length ? Math.min(...vy) : 0;
  const px = (x: number) => pad + (x - x0) * k;
  const py = (y: number) => size - pad - (y - y0) * k;
  const top = pad - 8;
  const bottom = size - pad + 8;
  const left = pad - 8;
  const right = size - pad + 8;
  const r = 7;
  return (
    <svg
      className="sg-preview"
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      role="img"
      aria-label={t("sg.preview")}
    >
      {xs.map((l, i) =>
        ox[i] === null ? null : (
          <g key={`x${i}`} opacity={l.visible ? 1 : 0.4}>
            <line
              x1={px(ox[i]!)}
              y1={top}
              x2={px(ox[i]!)}
              y2={bottom}
              stroke="currentColor"
              strokeDasharray={l.visible ? undefined : "3 2"}
            />
            <circle
              cx={px(ox[i]!)}
              cy={l.bubble === "end" ? top - r : bottom + r}
              r={r}
              fill="none"
              stroke="currentColor"
            />
            <text
              x={px(ox[i]!)}
              y={(l.bubble === "end" ? top - r : bottom + r) + 3}
              textAnchor="middle"
              fontSize="8"
              fill="currentColor"
            >
              {l.label}
            </text>
          </g>
        ),
      )}
      {ys.map((l, i) =>
        oy[i] === null ? null : (
          <g key={`y${i}`} opacity={l.visible ? 1 : 0.4}>
            <line
              x1={left}
              y1={py(oy[i]!)}
              x2={right}
              y2={py(oy[i]!)}
              stroke="currentColor"
              strokeDasharray={l.visible ? undefined : "3 2"}
            />
            <circle
              cx={l.bubble === "end" ? right + r : left - r}
              cy={py(oy[i]!)}
              r={r}
              fill="none"
              stroke="currentColor"
            />
            <text
              x={l.bubble === "end" ? right + r : left - r}
              y={py(oy[i]!) + 3}
              textAnchor="middle"
              fontSize="8"
              fill="currentColor"
            >
              {l.label}
            </text>
          </g>
        ),
      )}
    </svg>
  );
}
