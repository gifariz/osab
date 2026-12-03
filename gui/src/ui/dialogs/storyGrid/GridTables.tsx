import { t } from "../../../i18n";
import { letters, round } from "../../../model/grid";
import { DEFAULT_GRID_SPACING } from "../../../model/gridSystems";
import type { UnitFormat } from "../../../units/format";

export interface LineRow {
  label: string;
  /** The ordinate the line had when the window opened (absent: a new line). */
  orig?: number;
  /** Its ordinate, or in spacing mode the distance from the line before (the first line: its ordinate), as typed. */
  value: string;
  visible: boolean;
  bubble: "start" | "end";
}

export interface GeneralRow {
  label: string;
  x1: string;
  y1: string;
  x2: string;
  y2: string;
  visible: boolean;
  bubble: "start" | "end";
}

/** A grid system as edited: its place (the main one's are fixed) and its tables. */
export interface SystemState {
  name: string;
  x0: string;
  y0: string;
  rotation: string;
  /** Story range: both empty = every story. */
  top: string;
  bottom: string;
  xs: LineRow[];
  ys: LineRow[];
  general: GeneralRow[];
}

export type Axis = "x" | "y";

/** A grid line's name not used yet in its direction: the next letter (X) or number (Y). */
function newLineName(rows: LineRow[], axis: Axis): string {
  const used = new Set(rows.map((r) => r.label.trim()));
  for (let i = rows.length; ; i++) {
    const name = axis === "x" ? letters(i) : String(i + 1);
    if (!used.has(name)) return name;
  }
}

type GridRows = Pick<SystemState, "xs" | "ys" | "general">;

export function GridTables({
  sys,
  setSys,
  spacing,
  dist,
  U,
  ordinates,
  spacingOrdinate,
  setError,
}: {
  sys: GridRows;
  setSys(patch: Partial<GridRows>): void;
  spacing: boolean;
  dist: string;
  U: UnitFormat;
  ordinates(rows: LineRow[]): (number | null)[];
  spacingOrdinate(rows: LineRow[], i: number): number | null;
  setError(message: string): void;
}) {
  const xs = sys.xs;
  const ys = sys.ys;
  const setXs = (rows: LineRow[]) => setSys({ xs: rows });
  const setYs = (rows: LineRow[]) => setSys({ ys: rows });

  const tableOf = (axis: Axis) =>
    axis === "x" ? ([xs, setXs] as const) : ([ys, setYs] as const);
  const setLine = (axis: Axis, i: number, patch: Partial<LineRow>) => {
    const [rows, set] = tableOf(axis);
    set(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  };
  const addLine = (axis: Axis) => {
    const [rows, set] = tableOf(axis);
    const o = ordinates(rows).filter((v): v is number => v !== null);
    const step = o.length > 1 ? round(o[o.length - 1] - o[o.length - 2]) : DEFAULT_GRID_SPACING;
    const next = o.length ? round(o[o.length - 1] + step) : 0;
    const value =
      spacing && rows.length
        ? U.show(step, "distance")
        : U.show(next, "distance");
    set([
      ...rows,
      {
        label: newLineName(rows, axis),
        value,
        visible: true,
        bubble: axis === "x" ? "end" : "start",
      },
    ]);
  };
  const deleteLine = (axis: Axis, i: number) => {
    const [rows, set] = tableOf(axis);
    if (spacing && i + 1 < rows.length && i > 0) {
      // The line after keeps its place: its spacing grows by the deleted one's.
      const a = U.read(rows[i].value, "distance");
      const b = U.read(rows[i + 1].value, "distance");
      const next = rows.map((r) => ({ ...r }));
      if (a !== null && b !== null)
        next[i + 1].value = U.show(round(a + b), "distance");
      next.splice(i, 1);
      return set(next);
    }
    if (spacing && i === 0 && rows.length > 1) {
      // The second line becomes the first: its ordinate is kept.
      const o = spacingOrdinate(rows, 1);
      const next = rows.slice(1).map((r) => ({ ...r }));
      if (o !== null) next[0].value = U.show(o, "distance");
      return set(next);
    }
    set(rows.filter((_, k) => k !== i));
  };
  const sortLines = (axis: Axis) => {
    const [rows, set] = tableOf(axis);
    const o = ordinates(rows);
    if (o.some((v) => v === null)) return setError(t("sg.numbers"));
    const order = rows
      .map((r, i) => ({ r, at: o[i]! }))
      .sort((a, b) => a.at - b.at);
    if (!spacing) return set(order.map((x) => x.r));
    set(
      order.map((x, i) => ({
        ...x.r,
        value: U.show(
          i === 0 ? x.at : round(x.at - order[i - 1].at),
          "distance",
        ),
      })),
    );
  };

  const lineTable = (axis: Axis) => {
    const [rows] = tableOf(axis);
    const head = axis === "x" ? "sg.xLines" : "sg.yLines";
    return (
      <fieldset className="sg-lines">
        <legend>{t(head)}</legend>
        <div className="sg-scroll">
          <table className="data combo-rows">
            <thead>
              <tr>
                <th>{t("sg.lineId")}</th>
                <th>
                  {t(
                    spacing
                      ? "sg.spacing"
                      : axis === "x"
                        ? "sg.xOrdinate"
                        : "sg.yOrdinate",
                  )}{" "}
                  ({dist})
                </th>
                <th>{t("sg.visible")}</th>
                <th>{t("sg.bubble")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {rows.map((r, i) => (
                <tr key={i}>
                  <td>
                    <input
                      aria-label={t("sg.lineName", {
                        axis: axis.toUpperCase(),
                        n: i + 1,
                      })}
                      value={r.label}
                      onChange={(e) =>
                        setLine(axis, i, { label: e.target.value })
                      }
                      style={{ width: 48 }}
                    />
                  </td>
                  <td>
                    {spacing && i === 0 ? (
                      <input
                        aria-label={t("sg.lineValue", {
                          axis: axis.toUpperCase(),
                          n: i + 1,
                        })}
                        title={t("sg.firstOrdinate")}
                        value={r.value}
                        onChange={(e) =>
                          setLine(axis, i, { value: e.target.value })
                        }
                        style={{ width: 72 }}
                      />
                    ) : (
                      <input
                        aria-label={t("sg.lineValue", {
                          axis: axis.toUpperCase(),
                          n: i + 1,
                        })}
                        value={r.value}
                        onChange={(e) =>
                          setLine(axis, i, { value: e.target.value })
                        }
                        style={{ width: 72 }}
                      />
                    )}
                  </td>
                  <td className="center">
                    <input
                      type="checkbox"
                      aria-label={t("sg.lineVisible", {
                        axis: axis.toUpperCase(),
                        n: i + 1,
                      })}
                      checked={r.visible}
                      onChange={(e) =>
                        setLine(axis, i, { visible: e.target.checked })
                      }
                    />
                  </td>
                  <td>
                    <select
                      aria-label={t("sg.lineBubble", {
                        axis: axis.toUpperCase(),
                        n: i + 1,
                      })}
                      value={r.bubble}
                      onChange={(e) =>
                        setLine(axis, i, {
                          bubble: e.target.value as "start" | "end",
                        })
                      }
                    >
                      <option value="start">{t("sg.start")}</option>
                      <option value="end">{t("sg.end")}</option>
                    </select>
                  </td>
                  <td>
                    <button
                      aria-label={t("sg.deleteLine", { id: r.label })}
                      title={t("sg.deleteLine", { id: r.label })}
                      onClick={() => deleteLine(axis, i)}
                    >
                      ✕
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="buttons">
          <button onClick={() => addLine(axis)}>
            {t(axis === "x" ? "sg.addX" : "sg.addY")}
          </button>
          <button onClick={() => sortLines(axis)}>
            {t(axis === "x" ? "sg.sortX" : "sg.sortY")}
          </button>
        </div>
      </fieldset>
    );
  };

  return (
    <>
      {lineTable("x")}
      {lineTable("y")}
      <GeneralTable rows={sys.general} onChange={(general) => setSys({ general })} U={U} />
    </>
  );
}

/** A system's general grid lines: from (x1, y1) to (x2, y2) in the system's own coordinates. */
function GeneralTable({ rows, onChange, U }: { rows: GeneralRow[]; onChange(rows: GeneralRow[]): void; U: UnitFormat }) {
  const dist = U.label("distance");
  const set = (i: number, patch: Partial<GeneralRow>) => onChange(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const field = (i: number, key: "x1" | "y1" | "x2" | "y2") => (
    <td>
      <input aria-label={t("sg.generalField", { n: i + 1, field: key.toUpperCase() })} value={rows[i][key]} onChange={(e) => set(i, { [key]: e.target.value })} style={{ width: 52 }} />
    </td>
  );
  return (
    <fieldset className="sg-lines">
      <legend>{t("sg.general")}</legend>
      <div className="sg-scroll">
        <table className="data combo-rows">
          <thead>
            <tr>
              <th>{t("sg.lineId")}</th>
              <th>X1 ({dist})</th>
              <th>Y1 ({dist})</th>
              <th>X2 ({dist})</th>
              <th>Y2 ({dist})</th>
              <th>{t("sg.visible")}</th>
              <th>{t("sg.bubble")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i}>
                <td>
                  <input aria-label={t("sg.generalName", { n: i + 1 })} value={r.label} onChange={(e) => set(i, { label: e.target.value })} style={{ width: 44 }} />
                </td>
                {field(i, "x1")}
                {field(i, "y1")}
                {field(i, "x2")}
                {field(i, "y2")}
                <td className="center">
                  <input type="checkbox" aria-label={t("sg.generalVisible", { n: i + 1 })} checked={r.visible} onChange={(e) => set(i, { visible: e.target.checked })} />
                </td>
                <td>
                  <select aria-label={t("sg.generalBubble", { n: i + 1 })} value={r.bubble} onChange={(e) => set(i, { bubble: e.target.value as "start" | "end" })}>
                    <option value="start">{t("sg.start")}</option>
                    <option value="end">{t("sg.end")}</option>
                  </select>
                </td>
                <td>
                  <button aria-label={t("sg.deleteLine", { id: r.label })} title={t("sg.deleteLine", { id: r.label })} onClick={() => onChange(rows.filter((_, k) => k !== i))}>
                    ✕
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="buttons">
        <button
          onClick={() => {
            const used = new Set(rows.map((r) => r.label));
            let k = rows.length + 1;
            while (used.has(`L${k}`)) k++;
            const defaultEnd = U.show(DEFAULT_GRID_SPACING, "distance");
            onChange([...rows, { label: `L${k}`, x1: "0", y1: "0", x2: defaultEnd, y2: defaultEnd, visible: true, bubble: "end" }]);
          }}
        >
          {t("sg.addGeneral")}
        </button>
      </div>
    </fieldset>
  );
}
