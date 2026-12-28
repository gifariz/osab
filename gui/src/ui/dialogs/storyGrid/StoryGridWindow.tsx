// Define > Story Data and Edit > Edit Grid: one window for the stories, the reference planes and the grid.
// Stories: name and height of each story, top down, and the base's elevation; OK moves the structure with its
// stories and deleted stories take their structure with them (model/stories.ts). Reference planes: extra heights
// for plan views (not stories). Grid: one or more grid systems (the main one on the model's axes and every story,
// others with an origin, a rotation and a story range), each with its X and Y lines as tables (name, ordinate or
// spacing by a switch, visible, bubble end; added, deleted and sorted) and general lines from (x1, y1) to (x2, y2);
// the bubbles' size in model length; a small preview. OK applies everything in one undo step.

import { useState } from "react";

import { gridArgs, runCommandOut } from "../../../commands/registry";
import { t } from "../../../i18n";
import { editErrorText } from "../../../i18n/editError";
import { round } from "../../../model/grid";
import { EditError, gridOf } from "../../../model/ops";
import { gridTableOf } from "../../../model/ops/settings";
import { storyLevels, storyObjects, storyTableOf } from "../../../model/stories";
import { DEFAULT_BUBBLE, DEFAULT_GRID_SPACING, mainSystem, mainUnused } from "../../../model/gridSystems";
import type { GeneralLine, GridLine, GridSystem } from "../../../model/types";
import { useStore } from "../../../state/store";
import { useUnits } from "../../../units/useUnits";
import { Dialog } from "../../Dialog";
import { GridPreview } from "./GridPreview";
import { GridTables, type Axis, type GeneralRow, type LineRow, type SystemState } from "./GridTables";

const close = () => useStore.getState().openDialog(null);

interface StoryRowText {
  id: string;
  height: string;
  /** The story this row was (absent: added in the window). */
  from?: string;
}

interface PlaneRow {
  label: string;
  z: string;
}

/** A story name not used yet: Story1, Story2, … */
function newStoryName(rows: StoryRowText[], base: string): string {
  const used = new Set([base, ...rows.map((r) => r.id.trim())]);
  let k = rows.length + 1;
  while (used.has(`Story${k}`)) k++;
  return `Story${k}`;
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
    toState(mainSystem(g)),
    ...(g.systems ?? []).map(toState),
  ]);
  const [sel, setSel] = useState(mainUnused(g) ? 1 : 0);
  /** The main grid's row is left out while it holds nothing beside other systems. */
  const noMain = ([main, ...others]: SystemState[]) =>
    mainUnused({ name: main.name.trim(), x: main.xs, y: main.ys, general: main.general, systems: others });
  const [glue, setGlue] = useState(false);
  const [bubble, setBubble] = useState(U.show(g.bubble ?? DEFAULT_BUBBLE, "distance"));
  const sys = systems[Math.min(sel, systems.length - 1)];
  const setSys = (patch: Partial<SystemState>) => setSystems(systems.map((x, k) => (k === sel ? { ...x, ...patch } : x)));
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
    const size = U.read(bubble, "distance");
    const pl = planes.map((p) => ({
      label: p.label.trim(),
      z: U.read(p.z, "distance"),
    }));

    let grid, table;
    try {
      grid = gridTableOf(g, sysList, size, pl, glue, systems[0]);
      const z = U.read(baseZ, "distance");
      const heights = stories.map((r) => U.read(r.height, "distance"));
      table = storyTableOf(levels, baseName, z, stories, heights);
    } catch (e) {
      if (!(e instanceof EditError)) throw e;
      return setError(editErrorText(e));
    }
    // Nothing changed: no edit, the window goes on as after one.
    const done = table || grid ? runCommandOut("storyGrid.set", { stories: table, grid: gridArgs(grid) }) : { out: null };
    if (!done) return;
    const e = done.out;
    // A plan view at a story's level follows the story.
    const view = useStore.getState().view;
    if (table && view.kind === "plan") {
      const story = levels.find((l) => Math.abs(l.z - view.at) <= 1e-6);
      const row = story && table.find((r) => r.from === story.id);
      if (row) useStore.getState().setView({ ...view, at: row.z });
    }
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
                {systems.map((x, k) =>
                  k === 0 && sel !== 0 && noMain(systems) ? null : (
                    <option key={k} value={k}>
                      {x.name || "?"}
                    </option>
                  ),
                )}
              </select>
              <button
                onClick={() => {
                  const used = new Set(systems.map((x) => x.name));
                  let k = systems.length + (noMain(systems) ? 0 : 1);
                  while (used.has(`G${k}`)) k++;
                  const zero = U.show(0, "distance");
                  const six = U.show(DEFAULT_GRID_SPACING, "distance");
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
                  const left = systems.filter((_, k) => k !== sel);
                  // The last further system gone: the main grid is the grid again.
                  if (left.length === 1 && !left[0].name.trim()) left[0] = { ...left[0], name: "G1" };
                  setSystems(left);
                  setSel(noMain(left) ? 1 : 0);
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
            <GridPreview xs={sys.xs} ys={sys.ys} ordinates={ordinates} />
          </div>
          <div className="sg-tables">
            <GridTables
              sys={sys}
              setSys={setSys}
              spacing={spacing}
              dist={dist}
              U={U}
              ordinates={ordinates}
              spacingOrdinate={spacingOrdinate}
              setError={setError}
            />
          </div>
          <p className="hint">{t("sg.gridHint")}</p>
        </div>
      </div>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
