// Define > Story Data and Edit > Edit Grid: one window for the stories, the reference planes and the grid.
// Stories: name and height of each story, top down, and the base's elevation; OK moves the structure with its
// stories and deleted stories take their structure with them (model/stories.ts). Reference planes: extra heights
// for plan views (not stories). Grid: one or more grid systems (the main one on the model's axes and every story,
// others with an origin, a rotation and a story range), each with its X and Y lines as tables (name, ordinate or
// spacing by a switch, visible, bubble end; added, deleted and sorted) and general lines from (x1, y1) to (x2, y2);
// the bubbles' size in model length; a small preview. OK applies everything in one undo step.

import { useState } from "react";

import { t } from "../../i18n";
import { letters, round } from "../../model/grid";
import { EditError, gridOf, keepLoadFractions, memberLength, setGrid } from "../../model/ops";
import {
  applyStoryTable,
  rowsFromHeights,
  storyLevels,
  storyObjects,
  type StoryEdit,
} from "../../model/stories";
import { DEFAULT_BUBBLE } from "../../model/gridSystems";
import type { GeneralLine, Grid, GridLine, GridSystem, Model } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/format";
import { Dialog } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

interface StoryRowText {
  id: string;
  height: string;
  /** The story this row was (absent: added in the window). */
  from?: string;
}

interface LineRow {
  label: string;
  /** The ordinate the line had when the window opened (absent: a new line). */
  orig?: number;
  /** Its ordinate, or in spacing mode the distance from the line before (the first line: its ordinate), as typed. */
  value: string;
  visible: boolean;
  bubble: "start" | "end";
}

interface GeneralRow {
  label: string;
  x1: string;
  y1: string;
  x2: string;
  y2: string;
  visible: boolean;
  bubble: "start" | "end";
}

/** A grid system as edited: its place (the main one's are fixed) and its tables. */
interface SystemState {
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

interface PlaneRow {
  label: string;
  z: string;
}

type Axis = "x" | "y";

/** A story name not used yet: Story1, Story2, … */
function newStoryName(rows: StoryRowText[], base: string): string {
  const used = new Set([base, ...rows.map((r) => r.id.trim())]);
  let k = rows.length + 1;
  while (used.has(`Story${k}`)) k++;
  return `Story${k}`;
}

/** A grid line's name not used yet in its direction: the next letter (X) or number (Y). */
function newLineName(rows: LineRow[], axis: Axis): string {
  const used = new Set(rows.map((r) => r.label.trim()));
  for (let i = rows.length; ; i++) {
    const name = axis === "x" ? letters(i) : String(i + 1);
    if (!used.has(name)) return name;
  }
}

/** The bubble end of a line as the file keeps it (missing: X lines at the end, Y lines at the start). */
export const bubbleOf = (l: GridLine, axis: Axis): "start" | "end" =>
  l.bubble ?? (axis === "x" ? "end" : "start");

export function StoryGridDialog() {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const dist = U.label("distance");
  const g = gridOf(model);
  const levels = storyLevels(model);

  // Stories, bottom up (shown top down).
  const [baseName, setBaseName] = useState(levels[0]?.id ?? "Base");
  const [baseZ, setBaseZ] = useState(U.show(levels[0]?.z ?? 0, "distance"));
  const [stories, setStories] = useState<StoryRowText[]>(
    levels
      .slice(1)
      .map((s, k) => ({
        id: s.id,
        height: U.show(round(s.z - levels[k].z), "distance"),
        from: s.id,
      })),
  );
  // Reference planes.
  const [planes, setPlanes] = useState<PlaneRow[]>(
    (g.planes ?? []).map((p) => ({
      label: p.label,
      z: U.show(p.z, "distance"),
    })),
  );
  // Grid lines.
  const [spacing, setSpacing] = useState(false);
  const toRows = (lines: GridLine[], axis: Axis): LineRow[] =>
    lines.map((l) => ({
      label: l.label,
      orig: l.coord,
      value: U.show(l.coord, "distance"),
      visible: l.visible !== false,
      bubble: bubbleOf(l, axis),
    }));
  const toGeneral = (lines: GeneralLine[] | undefined): GeneralRow[] =>
    (lines ?? []).map((l) => ({
      label: l.label,
      x1: U.show(l.x1, "distance"),
      y1: U.show(l.y1, "distance"),
      x2: U.show(l.x2, "distance"),
      y2: U.show(l.y2, "distance"),
      visible: l.visible !== false,
      bubble: l.bubble ?? "end",
    }));
  const toState = (sys: GridSystem): SystemState => ({
    name: sys.name,
    x0: U.show(sys.x0 ?? 0, "distance"),
    y0: U.show(sys.y0 ?? 0, "distance"),
    rotation: String(sys.rotation ?? 0),
    top: sys.top ?? "",
    bottom: sys.bottom ?? "",
    xs: toRows(sys.x, "x"),
    ys: toRows(sys.y, "y"),
    general: toGeneral(sys.general),
  });
  const [systems, setSystems] = useState<SystemState[]>(() => [
    toState({ name: g.name ?? "G1", x: g.x, y: g.y, general: g.general }),
    ...(g.systems ?? []).map(toState),
  ]);
  const [sel, setSel] = useState(0);
  const [glue, setGlue] = useState(false);
  const [bubble, setBubble] = useState(U.show(g.bubble ?? DEFAULT_BUBBLE, "distance"));
  const sys = systems[Math.min(sel, systems.length - 1)];
  const setSys = (patch: Partial<SystemState>) => setSystems(systems.map((x, k) => (k === sel ? { ...x, ...patch } : x)));
  const xs = sys.xs;
  const ys = sys.ys;
  const setXs = (rows: LineRow[]) => setSys({ xs: rows });
  const setYs = (rows: LineRow[]) => setSys({ ys: rows });
  const [error, setError] = useState("");

  /** A row's ordinate in spacing mode: the first row's value is its ordinate, each later row's the distance from
   * the row before. */
  const spacingOrdinate = (rows: LineRow[], i: number): number | null => {
    let at = U.read(rows[0]?.value ?? "", "distance");
    for (let k = 1; k <= i; k++) {
      const s = U.read(rows[k].value, "distance");
      if (at === null || s === null) return null;
      at = round(at + s);
    }
    return at;
  };
  /** The ordinates of a table's rows (null where a number is missing). */
  const ordinates = (rows: LineRow[]): (number | null)[] =>
    spacing
      ? rows.map((_, i) => spacingOrdinate(rows, i))
      : rows.map((r) => U.read(r.value, "distance"));
  /** Ordinates <-> spacings: the first row keeps its ordinate, each next row the distance from the row before. */
  const switchMode = (toSpacing: boolean) => {
    if (toSpacing === spacing) return;
    const convert = (rows: LineRow[]): LineRow[] => {
      if (toSpacing) {
        const o = rows.map((r) => U.read(r.value, "distance"));
        return rows.map((r, i) => ({
          ...r,
          value:
            i === 0 || o[i] === null || o[i - 1] === null
              ? r.value
              : U.show(round(o[i]! - o[i - 1]!), "distance"),
        }));
      }
      const o = rows.map((_, i) => spacingOrdinate(rows, i));
      return rows.map((r, i) => ({
        ...r,
        value: o[i] === null ? r.value : U.show(o[i]!, "distance"),
      }));
    };
    setSystems(systems.map((x) => ({ ...x, xs: convert(x.xs), ys: convert(x.ys) })));
    setSpacing(toSpacing);
  };
  const tableOf = (axis: Axis) =>
    axis === "x" ? ([xs, setXs] as const) : ([ys, setYs] as const);
  const setLine = (axis: Axis, i: number, patch: Partial<LineRow>) => {
    const [rows, set] = tableOf(axis);
    set(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  };
  const addLine = (axis: Axis) => {
    const [rows, set] = tableOf(axis);
    const o = ordinates(rows).filter((v): v is number => v !== null);
    const step = o.length > 1 ? round(o[o.length - 1] - o[o.length - 2]) : 6;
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

  // What OK makes of the tables.
  const gridLines = (rows: LineRow[], axis: Axis): GridLine[] | null => {
    const o = ordinates(rows);
    if (o.some((v) => v === null)) return null;
    return rows.map((r, i) => {
      const line: GridLine = { label: r.label.trim(), coord: round(o[i]!) };
      if (!r.visible) line.visible = false;
      if (r.bubble !== (axis === "x" ? "end" : "start")) line.bubble = r.bubble;
      return line;
    });
  };

  const kept = new Set(stories.map((r) => r.from).filter(Boolean));
  const deleted = levels.slice(1).filter((s) => !kept.has(s.id));
  const lost = deleted
    .map((s) => ({ id: s.id, ...storyObjects(model, s.id) }))
    .filter(
      (d) => d.frames.length + d.areas.length + d.links.length + d.nodes.length,
    );

  /** A system's lines as the file keeps them, or an error text. */
  const systemOf = (st: SystemState, main: boolean): GridSystem | string => {
    const x = gridLines(st.xs, "x");
    const y = gridLines(st.ys, "y");
    if (!x || !y) return t("sg.numbers");
    const general: GeneralLine[] = [];
    for (const r of st.general) {
      const v = [r.x1, r.y1, r.x2, r.y2].map((q) => U.read(q, "distance"));
      if (v.some((q) => q === null)) return t("sg.numbers");
      if (Math.hypot(v[2]! - v[0]!, v[3]! - v[1]!) < 1e-9) return t("sg.generalLength", { id: r.label });
      const l: GeneralLine = { label: r.label.trim(), x1: round(v[0]!), y1: round(v[1]!), x2: round(v[2]!), y2: round(v[3]!) };
      if (!r.visible) l.visible = false;
      if (r.bubble !== "end") l.bubble = r.bubble;
      general.push(l);
    }
    const names = [...x, ...y, ...general].map((l) => l.label);
    if (names.some((n) => !n)) return t("sg.noName");
    const twice = names.find((n, i) => names.indexOf(n) !== i);
    if (twice) return t("sg.twice", { id: twice });
    for (const lines of [x, y]) {
      const c = lines.map((l) => l.coord).sort((a, b) => a - b);
      if (c.some((v, i) => i > 0 && Math.abs(v - c[i - 1]) < 1e-9)) return t("sg.sameCoord");
    }
    const out: GridSystem = { name: st.name.trim(), x, y };
    if (general.length) out.general = general;
    if (!main) {
      const x0 = U.read(st.x0, "distance");
      const y0 = U.read(st.y0, "distance");
      const rot = Number(st.rotation);
      if (x0 === null || y0 === null || !Number.isFinite(rot)) return t("sg.numbers");
      if (x0) out.x0 = round(x0);
      if (y0) out.y0 = round(y0);
      if (rot) out.rotation = rot;
      if (st.top) out.top = st.top;
      if (st.bottom) out.bottom = st.bottom;
    }
    return out;
  };

  const ok = () => {
    setError("");
    const made = systems.map((st, k) => systemOf(st, k === 0));
    const bad = made.findIndex((m) => typeof m === "string");
    if (bad >= 0) {
      setSel(bad);
      return setError(`${systems[bad].name}: ${made[bad] as string}`);
    }
    const sysList = made as GridSystem[];
    const sysNames = sysList.map((x) => x.name);
    if (sysNames.some((n) => !n)) return setError(t("sg.noSystemName"));
    const sameName = sysNames.find((n, i) => sysNames.indexOf(n) !== i);
    if (sameName) return setError(t("sg.systemTwice", { id: sameName }));
    const size = U.read(bubble, "distance");
    if (size === null || !(size > 0)) return setError(t("sg.bubbleSize"));
    const x = sysList[0].x;
    const y = sysList[0].y;
    const pl = planes.map((p) => ({
      label: p.label.trim(),
      z: U.read(p.z, "distance"),
    }));
    if (pl.some((p) => p.z === null || !p.label))
      return setError(t("sg.planes"));
    const z = U.read(baseZ, "distance");
    const heights = stories.map((r) => U.read(r.height, "distance"));
    if (z === null || heights.some((h) => h === null || !(h > 0)))
      return setError(t("sd.numbers"));

    const storiesChanged =
      levels.length > 0 &&
      (baseName.trim() !== levels[0].id ||
        Math.abs(z - levels[0].z) > 1e-9 ||
        stories.length !== levels.length - 1 ||
        stories.some(
          (r, k) =>
            r.from !== levels[k + 1].id ||
            r.id.trim() !== levels[k + 1].id ||
            Math.abs(heights[k]! - (levels[k + 1].z - levels[k].z)) > 1e-9,
        ));
    const table = storiesChanged
      ? rowsFromHeights(
          { id: baseName.trim(), z, from: levels[0]?.id },
          stories.map((r, k) => ({
            id: r.id.trim(),
            height: heights[k]!,
            from: r.from,
          })),
        )
      : null;
    // The grid as the file keeps it (only what differs from the defaults), compared with what it was.
    const shape = (gr: Partial<Grid>) =>
      JSON.stringify({
        name: gr.name && gr.name !== "G1" ? gr.name : undefined,
        x: gr.x,
        y: gr.y,
        general: gr.general?.length ? gr.general : undefined,
        systems: gr.systems?.length ? gr.systems : undefined,
        planes: gr.planes?.length ? gr.planes : undefined,
        bubble: gr.bubble !== undefined && Math.abs(gr.bubble - DEFAULT_BUBBLE) > 1e-9 ? gr.bubble : undefined,
      });
    const next: Partial<Grid> = {
      name: sysList[0].name,
      x,
      y,
      general: sysList[0].general,
      systems: sysList.slice(1),
      planes: pl.map((p) => ({ label: p.label, z: round(p.z!) })),
      bubble: round(size),
    };
    const gridChanged = shape(next) !== shape(g);

    // Glue: the joints on a moved X or Y line of the main grid move with it.
    const moved = (rows: LineRow[], lines: GridLine[]) => {
      const out = new Map<number, number>();
      rows.forEach((r, i) => {
        if (r.orig !== undefined && Math.abs(r.orig - lines[i].coord) > 1e-9) out.set(r.orig, lines[i].coord);
      });
      return out;
    };
    const glueX = glue ? moved(systems[0].xs, x) : new Map<number, number>();
    const glueY = glue ? moved(systems[0].ys, y) : new Map<number, number>();

    let edit: StoryEdit | null = null;
    const done =
      !storiesChanged && !gridChanged
        ? true
        : useStore.getState().edit((m: Model) => {
            let out = m;
            if (table) {
              edit = applyStoryTable(out, table);
              out = edit.model;
            }
            if (gridChanged) {
              const now = gridOf(out);
              const grid: Grid = { ...now, x, y };
              for (const k of ["name", "general", "systems", "planes", "bubble"] as const) delete grid[k];
              if (next.name !== "G1") grid.name = next.name;
              if (next.general?.length) grid.general = next.general;
              if (next.systems?.length) grid.systems = next.systems;
              if (next.planes?.length) grid.planes = next.planes;
              if (Math.abs(next.bubble! - DEFAULT_BUBBLE) > 1e-9) grid.bubble = next.bubble;
              const levels = grid.stories.map((st) => st.label);
              for (const sy of grid.systems ?? [])
                for (const lv of [sy.top, sy.bottom]) if (lv && !levels.includes(lv)) throw new EditError(t("sg.noStory", { id: lv, system: sy.name }));
              if (
                new Set([
                  ...grid.stories.map((s) => s.label),
                  ...(grid.planes ?? []).map((p) => p.label),
                ]).size !==
                grid.stories.length + (grid.planes?.length ?? 0)
              )
                throw new EditError(t("sg.planeName"));
              out = glueJoints(setGrid(out, grid), glueX, glueY);
            }
            return out;
          });
    if (!done) return;
    // A plan view at a story's level follows the story.
    const view = useStore.getState().view;
    if (table && view.kind === "plan") {
      const story = levels.find((l) => Math.abs(l.z - view.at) <= 1e-6);
      const row = story && table.find((r) => r.from === story.id);
      if (row) useStore.getState().setView({ ...view, at: row.z });
    }
    const e = edit as StoryEdit | null;
    if (e) {
      const parts: string[] = [];
      const n =
        e.deleted.frames.length +
        e.deleted.links.length +
        e.deleted.areas.length;
      if (n || e.deleted.nodes.length)
        parts.push(
          t("sd.deleted", { objects: n, joints: e.deleted.nodes.length }),
        );
      if (e.meshesCleared.length)
        parts.push(t("sd.meshes", { list: e.meshesCleared.join(", ") }));
      if (e.windRowsRemoved) parts.push(t("sd.wind", { n: e.windRowsRemoved }));
      if (e.codeStoriesRemoved) parts.push(t("sd.codeStories", { n: e.codeStoriesRemoved }));
      if (parts.length) useStore.getState().notify(parts.join(" "));
    }
    close();
  };

  // Stories table helpers.
  const setStory = (i: number, patch: Partial<StoryRowText>) =>
    setStories(stories.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const removeStory = (i: number) => {
    const next = stories.map((r) => ({ ...r }));
    const h = U.read(next[i].height, "distance");
    if (i + 1 < next.length && h !== null) {
      const above = U.read(next[i + 1].height, "distance");
      if (above !== null)
        next[i + 1].height = U.show(round(above + h), "distance");
    }
    next.splice(i, 1);
    setStories(next);
  };
  const insertStory = (i: number) => {
    const h = i >= 0 ? stories[i].height : U.show(3, "distance");
    const next = [...stories];
    next.splice(i + 1, 0, { id: newStoryName(stories, baseName), height: h });
    setStories(next);
  };
  let level = U.read(baseZ, "distance");
  const elevation = stories.map((r) => {
    const h = U.read(r.height, "distance");
    level = level !== null && h !== null ? round(level + h) : null;
    return level;
  });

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
    <Dialog
      title={t("sg.title")}
      wide
      buttons={
        <>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <div className="sg-layout">
        <div className="sg-col">
          <fieldset>
            <legend>{t("sg.stories")}</legend>
            <p className="hint">{t("sd.hint")}</p>
            <table className="data combo-rows">
              <thead>
                <tr>
                  <th>{t("sd.story")}</th>
                  <th>
                    {t("sd.height")} ({dist})
                  </th>
                  <th>
                    {t("sd.elevation")} ({dist})
                  </th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {stories
                  .map((r, i) => ({ r, i }))
                  .reverse()
                  .map(({ r, i }) => (
                    <tr key={i}>
                      <td>
                        <input
                          aria-label={t("sd.nameOf", { n: i + 1 })}
                          value={r.id}
                          onChange={(e) => setStory(i, { id: e.target.value })}
                          style={{ width: 100 }}
                        />
                      </td>
                      <td>
                        <input
                          aria-label={t("sd.heightOf", { n: i + 1 })}
                          value={r.height}
                          onChange={(e) =>
                            setStory(i, { height: e.target.value })
                          }
                          style={{ width: 70 }}
                        />
                      </td>
                      <td className="num">
                        {elevation[i] === null
                          ? ""
                          : U.fmt(elevation[i]!, "distance", 0, 7)}
                      </td>
                      <td>
                        <button
                          aria-label={t("sd.insertAbove", { id: r.id })}
                          title={t("sd.insertAbove", { id: r.id })}
                          onClick={() => insertStory(i)}
                        >
                          +
                        </button>
                        <button
                          aria-label={t("sd.delete", { id: r.id })}
                          title={t("sd.delete", { id: r.id })}
                          onClick={() => removeStory(i)}
                        >
                          ✕
                        </button>
                      </td>
                    </tr>
                  ))}
                <tr>
                  <td>
                    <input
                      aria-label={t("sd.baseName")}
                      value={baseName}
                      onChange={(e) => setBaseName(e.target.value)}
                      style={{ width: 100 }}
                    />
                  </td>
                  <td />
                  <td>
                    <input
                      aria-label={t("sd.baseElevation")}
                      value={baseZ}
                      onChange={(e) => setBaseZ(e.target.value)}
                      style={{ width: 70 }}
                    />
                  </td>
                  <td>
                    <button
                      aria-label={t("sd.insertAbove", { id: baseName })}
                      title={t("sd.insertAbove", { id: baseName })}
                      onClick={() => insertStory(-1)}
                    >
                      +
                    </button>
                  </td>
                </tr>
              </tbody>
            </table>
            {lost.map((d) => (
              <p key={d.id} className="error">
                {t("sd.willDelete", {
                  id: d.id,
                  objects: d.frames.length + d.areas.length + d.links.length,
                  joints: d.nodes.length,
                })}
              </p>
            ))}
          </fieldset>
          <fieldset>
            <legend>{t("sg.planesTitle")}</legend>
            <p className="hint">{t("sg.planesHint")}</p>
            <table className="data combo-rows">
              <thead>
                <tr>
                  <th>{t("sg.planeName2")}</th>
                  <th>Z ({dist})</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {planes.map((p, i) => (
                  <tr key={i}>
                    <td>
                      <input
                        aria-label={t("sg.planeNameOf", { n: i + 1 })}
                        value={p.label}
                        onChange={(e) =>
                          setPlanes(
                            planes.map((x, k) =>
                              k === i ? { ...x, label: e.target.value } : x,
                            ),
                          )
                        }
                        style={{ width: 100 }}
                      />
                    </td>
                    <td>
                      <input
                        aria-label={t("sg.planeZOf", { n: i + 1 })}
                        value={p.z}
                        onChange={(e) =>
                          setPlanes(
                            planes.map((x, k) =>
                              k === i ? { ...x, z: e.target.value } : x,
                            ),
                          )
                        }
                        style={{ width: 70 }}
                      />
                    </td>
                    <td>
                      <button
                        aria-label={t("sg.deletePlane", { id: p.label })}
                        title={t("sg.deletePlane", { id: p.label })}
                        onClick={() =>
                          setPlanes(planes.filter((_, k) => k !== i))
                        }
                      >
                        ✕
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="buttons">
              <button
                onClick={() =>
                  setPlanes([
                    ...planes,
                    {
                      label: `RP${planes.length + 1}`,
                      z: U.show(0, "distance"),
                    },
                  ])
                }
              >
                {t("sg.addPlane")}
              </button>
            </div>
          </fieldset>
        </div>
        <div className="sg-col">
          <fieldset className="sg-systems">
            <legend>{t("sg.systems")}</legend>
            <div className="row">
              <select aria-label={t("sg.system")} value={sel} onChange={(e) => setSel(Number(e.target.value))}>
                {systems.map((x, k) => (
                  <option key={k} value={k}>
                    {x.name || "?"}
                  </option>
                ))}
              </select>
              <button
                onClick={() => {
                  const used = new Set(systems.map((x) => x.name));
                  let k = systems.length + 1;
                  while (used.has(`G${k}`)) k++;
                  const zero = U.show(0, "distance");
                  const six = U.show(6, "distance");
                  setSystems([
                    ...systems,
                    {
                      name: `G${k}`,
                      x0: zero,
                      y0: zero,
                      rotation: "0",
                      top: "",
                      bottom: "",
                      xs: [{ label: "A", value: zero, visible: true, bubble: "end" }, { label: "B", value: six, visible: true, bubble: "end" }],
                      ys: [{ label: "1", value: zero, visible: true, bubble: "start" }, { label: "2", value: six, visible: true, bubble: "start" }],
                      general: [],
                    },
                  ]);
                  setSel(systems.length);
                }}
              >
                {t("sg.addSystem")}
              </button>
              <button
                disabled={sel === 0}
                onClick={() => {
                  setSystems(systems.filter((_, k) => k !== sel));
                  setSel(0);
                }}
              >
                {t("sg.deleteSystem")}
              </button>
            </div>
            <label className="row">
              <span>{t("sg.systemName")}</span>
              <input aria-label={t("sg.systemName")} value={sys.name} onChange={(e) => setSys({ name: e.target.value })} style={{ width: 80 }} />
            </label>
            {sel === 0 ? (
              <p className="hint note">{t("sg.mainSystem")}</p>
            ) : (
              <>
                <div className="row">
                  <label>
                    {t("sg.originX")} <input aria-label={t("sg.originX")} value={sys.x0} onChange={(e) => setSys({ x0: e.target.value })} style={{ width: 60 }} />
                  </label>{" "}
                  <label>
                    {t("sg.originY")} <input aria-label={t("sg.originY")} value={sys.y0} onChange={(e) => setSys({ y0: e.target.value })} style={{ width: 60 }} />
                  </label>{" "}
                  {dist}{" "}
                  <label>
                    {t("sg.rotation")} <input aria-label={t("sg.rotation")} value={sys.rotation} onChange={(e) => setSys({ rotation: e.target.value })} style={{ width: 50 }} />
                  </label>{" "}
                  °
                </div>
                <div className="row">
                  <label>
                    {t("sg.bottomStory")}{" "}
                    <select aria-label={t("sg.bottomStory")} value={sys.bottom} onChange={(e) => setSys({ bottom: e.target.value })}>
                      <option value="">{t("sg.anyStory")}</option>
                      {g.stories.map((st) => (
                        <option key={st.label} value={st.label}>
                          {st.label}
                        </option>
                      ))}
                    </select>
                  </label>{" "}
                  <label>
                    {t("sg.topStory")}{" "}
                    <select aria-label={t("sg.topStory")} value={sys.top} onChange={(e) => setSys({ top: e.target.value })}>
                      <option value="">{t("sg.anyStory")}</option>
                      {g.stories.map((st) => (
                        <option key={st.label} value={st.label}>
                          {st.label}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
              </>
            )}
            <label className="row">
              <span>{t("sg.bubbleSizeLabel")}</span>
              <input aria-label={t("sg.bubbleSizeLabel")} value={bubble} onChange={(e) => setBubble(e.target.value)} style={{ width: 60 }} /> {dist}
            </label>
          </fieldset>
          <div className="sg-grid-head">
            <div role="radiogroup" aria-label={t("sg.show")}>
              <label>
                <input
                  type="radio"
                  name="sg-mode"
                  checked={!spacing}
                  onChange={() => switchMode(false)}
                />{" "}
                {t("sg.asOrdinates")}
              </label>{" "}
              <label>
                <input
                  type="radio"
                  name="sg-mode"
                  checked={spacing}
                  onChange={() => switchMode(true)}
                />{" "}
                {t("sg.asSpacings")}
              </label>
              <label className="check" title={t("sg.glueHint")}>
                <input type="checkbox" checked={glue} onChange={(e) => setGlue(e.target.checked)} /> {t("sg.glue")}
              </label>
            </div>
            <GridPreview xs={xs} ys={ys} ordinates={ordinates} />
          </div>
          <div className="sg-tables">
            {lineTable("x")}
            {lineTable("y")}
            <GeneralTable rows={sys.general} onChange={(general) => setSys({ general })} dist={dist} />
          </div>
          <p className="hint">{t("sg.gridHint")}</p>
        </div>
      </div>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

/** A small plan of the grid: X lines across, Y lines along, bubbles at their ends, hidden lines dashed. */
function GridPreview({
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

/** A system's general grid lines: from (x1, y1) to (x2, y2) in the system's own coordinates. */
function GeneralTable({ rows, onChange, dist }: { rows: GeneralRow[]; onChange(rows: GeneralRow[]): void; dist: string }) {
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
            onChange([...rows, { label: `L${k}`, x1: "0", y1: "0", x2: "6", y2: "6", visible: true, bubble: "end" }]);
          }}
        >
          {t("sg.addGeneral")}
        </button>
      </div>
    </fieldset>
  );
}

/**
 * The model with the joints on moved grid lines moved with them (old ordinate -> new, by X and by Y): frame loads keep
 * their fraction of the length; areas whose joints moved lose their stored mesh.
 */
export function glueJoints(m: Model, xs: Map<number, number>, ys: Map<number, number>): Model {
  if (!xs.size && !ys.size) return m;
  const to = (map: Map<number, number>, v: number) => {
    for (const [a, b] of map) if (Math.abs(a - v) < 1e-6) return b;
    return undefined;
  };
  const before = new Map(m.frames.map((f) => [f.id, memberLength(m, f.id)]));
  const out: Model = structuredClone(m);
  const movedNodes = new Set<string>();
  for (const n of out.nodes) {
    const x = to(xs, n.x);
    const y = to(ys, n.y);
    if (x !== undefined) n.x = x;
    if (y !== undefined) n.y = y;
    if (x !== undefined || y !== undefined) movedNodes.add(n.id);
  }
  for (const a of out.areas) if (a.user_mesh && a.nodes.some((n) => movedNodes.has(n))) delete a.user_mesh;
  keepLoadFractions(out, before);
  return out;
}
