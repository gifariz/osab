// Display > Pushover Curve and Display > Histories:
// the chosen cases with steps, one monitor's history against another's, or against time, in the plot panel (the
// pushover curve: base shear against the roof's displacement by default; histories: a monitor against time). The
// cursor is the step shown: moving it shows that saved step of the first case in the views and tables when the step
// keeps its values, and picking a step there moves it.

import { useState } from "react";

import { t } from "../../i18n";
import { casesWithSteps, curveOf, defaultAxes, monitorQuantity, stepTimeUnit } from "../../model/pushoverCurve";
import { stageStepLabel } from "../../scene/stageLabels";
import type { Monitor } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog } from "../Dialog";
import { PlotPanel } from "../plot/PlotPanel";
import { useHistories, useStepCursor, useStepTable, useStepTables } from "../stepTables";
import { measureText } from "./MonitorDialogs";

/** The horizontal axis "time" (the rows' times) in place of a monitor. */
const TIME = "\u0001time";

export function PushoverCurveDialog({ mode = "pushover" }: { mode?: "pushover" | "histories" }) {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const caseKey = useStore((s) => s.display.caseId);
  const U = useUnits();
  const all = casesWithSteps(results);
  const monitors = model.monitors ?? [];
  const shownId = caseKey?.split("|")[0] ?? null;
  const [ids, setIds] = useState<string[]>(() => (shownId && all.includes(shownId) ? [shownId] : all.slice(0, 1)));
  const [axes, setAxes] = useState(() => {
    const d = defaultAxes(model, ids);
    return mode === "histories" ? { x: TIME, y: d.x ?? monitors[0]?.id ?? null } : d;
  });
  const [turn, setTurn] = useState(mode === "pushover");
  const chosen = ids.filter((id) => all.includes(id));
  const byTime = axes.x === TIME;
  const x = monitors.find((mon) => mon.id === axes.x);
  const y = monitors.find((mon) => mon.id === axes.y);
  const histories = useHistories(results, chosen, y && (x || byTime) ? (byTime ? [y.id] : [x!.id, y.id]) : []);
  const tables = useStepTables(byTime ? results : null, chosen);
  const table = useStepTable(results, chosen[0] ?? null);
  const byDays = stepTimeUnit(byTime ? tables : [table]) === "days";

  const value = (mon: Monitor | undefined, v: number) => {
    const q = mon && monitorQuantity(mon);
    return q ? U.value(v, q) : v;
  };
  const curves = chosen.flatMap((id, k) => {
    const h0 = histories[k];
    if (!h0) return [];
    // Against time: each row's time (the case's own grid) beside the monitor's value.
    const rows = tables[k]?.rows;
    if (byTime && (!rows || rows.length !== h0.rows.length)) return [];
    const h = byTime ? { ...h0, rows: h0.rows.map((r, i) => [rows![i].time, r[0]]) } : h0;
    const c = curveOf(h, turn);
    return [{ id, turned: c.turned, points: c.points.map(([a, b]) => [byTime ? a : value(x, a), value(y, b)] as [number, number]) }];
  });
  const axis = (mon: Monitor | undefined, sign: string) => {
    if (byTime && mon === x) return t(byDays ? "hi.timeDays" : "hi.time");
    if (!mon) return "";
    const q = monitorQuantity(mon);
    return `${sign}${mon.id}: ${measureText(mon, model)}${q ? ` (${U.label(q)})` : ""}`;
  };
  const turned = curves.length > 0 && curves.every((c) => c.turned);
  // Saved-step cap notes from the solver for each chosen nonlinear static case.
  const capNotes = chosen.flatMap((id) =>
    (results?.notes ?? []).filter((n) => n.startsWith(`Nonlinear static case ${id}: `) && n.includes("save.max_steps")),
  );
  // The cursor: every saved row of the first case; the views follow to the rows that keep their values.
  const { cursor, onCursor, away } = useStepCursor(table, chosen[0] ?? null);
  const cursorLabel =
    cursor !== null && table?.coordinate === "stage" && chosen[0] && table.rows[cursor]
      ? stageStepLabel({ model, caseId: chosen[0], table, stepNumber: table.rows[cursor].number })
      : null;

  const monitorSelect = (label: string, value: string | null, set: (v: string) => void, time = false) => (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value ?? ""} onChange={(e) => set(e.target.value)}>
        {value === null && <option value="">—</option>}
        {time && <option value={TIME}>{t(byDays ? "hi.timeDaysOption" : "hi.timeOption")}</option>}
        {monitors.map((mon) => (
          <option key={mon.id} value={mon.id}>
            {mon.id} ({measureText(mon, model)})
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <Dialog title={t(mode === "histories" ? "hi.title" : "po.title")} wide buttons={<button onClick={() => useStore.getState().openDialog(null)}>{t("dlg.close")}</button>}>
      {!all.length ? (
        <p className="hint note">{t("po.noCases")}</p>
      ) : (
        <div className="pushover-curve">
          <fieldset className="row checks">
            <legend>{t("po.cases")}</legend>
            {all.map((id) => (
              <label key={id} className="check">
                <input
                  type="checkbox"
                  aria-label={t("po.case", { id })}
                  checked={chosen.includes(id)}
                  onChange={(e) => setIds(e.target.checked ? all.filter((c) => c === id || chosen.includes(c)) : chosen.filter((c) => c !== id))}
                />{" "}
                {id}
              </label>
            ))}
          </fieldset>
          {monitorSelect(t("po.x"), axes.x, (v) => setAxes({ ...axes, x: v }), true)}
          {monitorSelect(t("po.y"), axes.y, (v) => setAxes({ ...axes, y: v }))}
          <label className="check">
            <input type="checkbox" aria-label={t("po.turn")} checked={turn} onChange={(e) => setTurn(e.target.checked)} /> {t("po.turn")}
          </label>
          {!monitors.length || !(x || byTime) || !y ? (
            <p className="hint note">{t("po.noMonitors")}</p>
          ) : (
            <>
              <PlotPanel label={t(mode === "histories" ? "hi.plot" : "po.plot")} x={axis(x, "")} y={axis(y, turned ? "−" : "")} curves={curves.map((c) => ({ label: c.turned && !turned ? `${c.id} (−)` : c.id, points: c.points }))} cursor={cursor} cursorLabel={cursorLabel} onCursor={onCursor} />
              {capNotes.map((note, i) => (
                <p key={i} className="hint note" data-testid="pushover-cap-note">
                  {note}
                </p>
              ))}
              {away && <p className="hint note">{away.shown !== null ? t("po.notKept", { n: away.step, m: away.shown }) : t("po.notKeptNone", { n: away.step })}</p>}
              {chosen.length > 0 && curves.length < chosen.length && histories.length === chosen.length && <p className="hint note">{t("po.noHistories")}</p>}
              <p className="hint">{t("po.hint")}</p>
            </>
          )}
        </div>
      )}
    </Dialog>
  );
}
