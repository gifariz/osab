// Assign > Frame Assignments > Output Stations: where the selected frames' results are reported, by a largest spacing or a
// least number, or the default (beams at most 0.5 m apart, columns and braces 3 stations; solver/src/recovery/stations.rs).

import { useState } from "react";

import { t, tn } from "../../i18n";
import { EditError, setFrameOutputStations } from "../../model/ops";
import type { Frame, OutputStations } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog, NumberField, parseNumber } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

type Mode = "default" | "spacing" | "number";

const modeOf = (f?: Frame): Mode => (!f?.output_stations ? "default" : "max_spacing" in f.output_stations ? "spacing" : "number");

export function OutputStationsDialog() {
  const model = useStore((s) => s.model);
  const frames = useStore((s) => s.selection.frames);
  const own = frames.map((id) => model.frames.find((f) => f.id === id));
  const mixed = new Set(own.map((f) => JSON.stringify(f?.output_stations ?? null))).size > 1;
  const first = own[0]?.output_stations;
  const U = useUnits();
  const [mode, setMode] = useState<Mode>(() => modeOf(own[0]));
  const [spacing, setSpacing] = useState(first && "max_spacing" in first ? U.show(first.max_spacing, "distance") : "");
  const [count, setCount] = useState(first && "min_number" in first ? String(first.min_number) : "3");
  const apply = (ok: boolean) => {
    const done = useStore.getState().edit((m) => {
      let stations: OutputStations | null = null;
      if (mode === "spacing") {
        const s = U.read(spacing, "distance");
        if (s === null) throw new EditError("err.outputSpacing");
        stations = { max_spacing: s };
      }
      if (mode === "number") {
        const n = parseNumber(count);
        if (n === null) throw new EditError("err.outputNumber");
        stations = { min_number: n };
      }
      return setFrameOutputStations(m, frames, stations);
    });
    if (done && ok) close();
  };
  const choices: [Mode, string][] = [
    ["default", t("os.default")],
    ["spacing", t("os.spacing")],
    ["number", t("os.number")],
  ];
  return (
    <Dialog
      title={tn("os.title", frames.length)}
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>
            {t("dlg.ok")}
          </button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <div className="radio-list">
        {choices.map(([m, label]) => (
          <label key={m}>
            <input type="radio" name="output-stations" checked={mode === m} onChange={() => setMode(m)} /> {label}
          </label>
        ))}
      </div>
      {mode === "spacing" && <NumberField label={t("os.maxSpacing")} value={spacing} onChange={setSpacing} unit={U.label("distance")} />}
      {mode === "number" && <NumberField label={t("os.minNumber")} value={count} onChange={setCount} />}
      {mixed && <p className="hint note">{t("os.mixed")}</p>}
      <p className="hint">{t("os.hint")}</p>
    </Dialog>
  );
}
