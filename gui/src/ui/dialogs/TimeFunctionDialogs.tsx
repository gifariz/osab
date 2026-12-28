// Define > Time Functions: functions of time as values at equal steps, as points
// (time, value), as a sine wave (period or frequency, amplitude, cycles, steps per cycle, phase in degrees, ramp-up
// cycles, start; sampled as the solver samples it), or read from a record file beside the model (header lines left out, values or time-value pairs,
// the step), with the copy inside kept or not; the function's plot; and the state of a record file not found.
// Saved through the named commands `timeFunction.set` and `timeFunction.delete`.

import { useEffect, useState } from "react";

import { runCommand } from "../../commands/registry";
import { messageText, t } from "../../i18n";
import { backend } from "../../ipc/backend";
import { functionPoints, missingRecord, sineFields, withRecord } from "../../model/records";
import type { TimeFunction } from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { PlotPanel } from "../plot/PlotPanel";
import { ListPicker, initialItem } from "./DefineDialogs";
import { runInForm } from "./runInForm";

type Kind = "values" | "points" | "file" | "sine";

const kindOf = (f?: TimeFunction): Kind => (f?.sine ? "sine" : f?.file !== undefined ? "file" : f?.points?.length ? "points" : "values");

/** Numbers typed or pasted: separated by spaces, tabs, commas, semicolons or lines (null: one is not a number). */
function readList(text: string): number[] | null {
  const out: number[] = [];
  for (const tok of text.split(/[\s,;]+/).filter((x) => x)) {
    const v = Number(tok);
    if (!Number.isFinite(v)) return null;
    out.push(v);
  }
  return out;
}

/** Points typed or pasted: a time and a value per line (null: a line is not two numbers). */
function readPairs(text: string): [number, number][] | null {
  const out: [number, number][] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const n = readList(line);
    if (!n || n.length !== 2) return null;
    out.push([n[0], n[1]]);
  }
  return out;
}

/** The functions' record files that the run would not find (and that have no copy), by name. */
function useMissing(fns: TimeFunction[] | undefined): string[] {
  const path = useStore((s) => s.filePath);
  const [missing, setMissing] = useState<string[]>([]);
  // `fns` is the model's own list (kept between renders), so this runs again only when the list or the file changes.
  useEffect(() => {
    let live = true;
    const withFiles = (fns ?? []).filter((f) => f.file !== undefined);
    void Promise.all(withFiles.map((f) => backend.readRecord(path, f).then((r) => (missingRecord(r.function) ? f.id : null)).catch(() => f.id))).then((ids) => {
      const next = ids.filter((x): x is string => x !== null);
      if (live) setMissing((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    });
    return () => {
      live = false;
    };
  }, [fns, path]);
  return missing;
}

/** Define > Time Functions: the list and the form of the one picked (or a new one). */
export function TimeFunctionsDialog() {
  const model = useStore((s) => s.model);
  const list = model.time_functions ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  const current = list.find((f) => f.id === selected);
  const missing = useMissing(model.time_functions);
  return (
    <Dialog title={t("tf.title")} wide buttons={<button onClick={() => useStore.getState().openDialog(null)}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <div>
          <ListPicker label={t("tf.list")} items={list.map((f) => f.id)} selected={selected} onSelect={setSelected} />
          {missing.length > 0 && <p className="hint note">{t("tf.missingList", { list: missing.join(", ") })}</p>}
        </div>
        <FunctionForm key={selected ?? "(new)"} fn={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

function FunctionForm({ fn, onSaved }: { fn?: TimeFunction; onSaved(id: string | null): void }) {
  const path = useStore((s) => s.filePath);
  const browser = backend.kind === "browser";
  const [id, setId] = useState(fn?.id ?? "");
  const [kind, setKind] = useState<Kind>(kindOf(fn));
  const [dt, setDt] = useState(inputNumber(fn?.dt ?? 0.01));
  const [valuesText, setValuesText] = useState(() => (fn?.file === undefined ? (fn?.values ?? []).map(inputNumber).join("\n") : ""));
  const [pointsText, setPointsText] = useState(() => (fn?.file === undefined ? (fn?.points ?? []).map(([a, b]) => `${inputNumber(a)}\t${inputNumber(b)}`).join("\n") : ""));
  // A record file: where it is, how it is read, and what was last read from it (the copy, or the file's text in the browser).
  const [file, setFile] = useState(fn?.file ?? "");
  const [skip, setSkip] = useState(String(fn?.skip ?? 0));
  const [columns, setColumns] = useState<"values" | "time-value">(fn?.columns ?? "values");
  const [count, setCount] = useState(fn?.count !== undefined ? String(fn.count) : "");
  const [keepCopy, setKeepCopy] = useState(browser || !!(fn?.values?.length || fn?.points?.length));
  const [read, setRead] = useState<TimeFunction | null>(() => (fn?.file !== undefined && (fn.values?.length || fn.points?.length) ? fn : null));
  const [text, setText] = useState<string | null>(null);
  const [notes, setNotes] = useState<string[]>([]);
  const [error, setError] = useState("");
  // A sine wave: its fields as typed (the period or its frequency, whichever was entered).
  const sine0 = sineFields(fn?.sine ?? {});
  const [byFrequency, setByFrequency] = useState(false);
  const [period, setPeriod] = useState(inputNumber(sine0.period));
  const [amplitude, setAmplitude] = useState(inputNumber(sine0.amplitude));
  const [cycles, setCycles] = useState(inputNumber(sine0.cycles));
  const [steps, setSteps] = useState(String(sine0.steps_per_cycle));
  const [phase, setPhase] = useState(inputNumber(sine0.phase));
  const [ramp, setRamp] = useState(inputNumber(sine0.ramp_cycles));
  const [start, setStart] = useState(inputNumber(sine0.start));
  /** Switches between the period and the frequency, the number turned to the other. */
  const toggleFrequency = (on: boolean) => {
    const v = parseNumber(period);
    if (v !== null && v > 0) setPeriod(inputNumber(Number((1 / v).toPrecision(12))));
    setByFrequency(on);
  };

  /** The record file's reading settings as a function (without a copy). */
  const recordSpec = (): TimeFunction | null => {
    const [s, d, c] = [parseNumber(skip, true), parseNumber(dt), count.trim() ? parseNumber(count) : undefined];
    if (s === null || d === null || c === null) return null;
    return { id, file, ...(s ? { skip: s } : {}), columns, ...(columns === "values" ? { dt: d } : {}), ...(c !== undefined ? { count: c } : {}) };
  };
  /** Reads the record file again: the desktop app from beside the saved model, the browser from the text picked. */
  const readFile = async (spec = recordSpec(), picked = text) => {
    setError("");
    if (!spec || !spec.file) return;
    if (picked !== null) {
      const r = withRecord(spec, picked);
      if ("error" in r) {
        setRead(null);
        setNotes([messageText(r.error)]);
      } else {
        setRead(r);
        setNotes([]);
      }
      return;
    }
    try {
      const r = await backend.readRecord(path, spec);
      setRead(missingRecord(r.function) ? null : r.function);
      setNotes(r.notes);
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
  };
  // The file of a saved function is read when the form opens (its state shows at once).
  useEffect(() => {
    if (fn?.file !== undefined) void readFile();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const choose = async () => {
    setError("");
    try {
      const picked = await backend.pickRecordFile(path);
      if (!picked) return;
      setFile(picked.file);
      setText(picked.text ?? null);
      const spec = recordSpec();
      if (spec) await readFile({ ...spec, file: picked.file }, picked.text ?? null);
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
  };

  /** The function as the form gives it, or the message of a field that is not a number. */
  const build = (): TimeFunction | string => {
    if (kind === "sine") {
      const v = [period, amplitude, cycles, steps, phase, ramp, start].map((x) => parseNumber(x));
      if (v.some((x) => x === null)) return t("dlg.enterNumbers");
      const [p, a, c, n, ph, r, st] = v as number[];
      return { id, sine: { period: byFrequency ? 1 / p : p, amplitude: a, cycles: c, steps_per_cycle: n, phase: ph, ramp_cycles: r, start: st } };
    }
    if (kind === "values") {
      const v = readList(valuesText);
      const d = parseNumber(dt);
      if (!v || d === null) return t("tf.notNumbers");
      return { id, dt: d, values: v };
    }
    if (kind === "points") {
      const p = readPairs(pointsText);
      return p ? { id, points: p } : t("tf.notPairs");
    }
    const spec = recordSpec();
    if (!spec) return t("tf.notNumbers");
    if (!keepCopy || !read) return spec;
    return read.points?.length ? { ...spec, points: read.points } : { ...spec, values: read.values ?? [] };
  };
  const save = () => {
    const f = build();
    if (typeof f === "string") return setError(f);
    if (runInForm(() => runCommand("timeFunction.set", { oldId: fn?.id ?? null, fn: f }), setError)) onSaved(id.trim());
  };
  // The plot: what the form holds now (a record file: what was last read from it).
  const shown = (() => {
    const f = kind === "file" ? read : build();
    return f && typeof f !== "string" ? functionPoints(f) : [];
  })();

  return (
    <div className="define-form">
      <h4>{fn ? t("tf.one", { id: fn.id }) : t("tf.new")}</h4>
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("tf.kind")}</span>
        <select aria-label={t("tf.kind")} value={kind} onChange={(e) => setKind(e.target.value as Kind)}>
          <option value="values">{t("tf.kindValues")}</option>
          <option value="points">{t("tf.kindPoints")}</option>
          <option value="sine">{t("tf.kindSine")}</option>
          <option value="file">{t("tf.kindFile")}</option>
        </select>
      </label>
      {kind === "sine" && (
        <>
          <label className="row">
            <span>{t("tf.sineBy")}</span>
            <select aria-label={t("tf.sineBy")} value={byFrequency ? "frequency" : "period"} onChange={(e) => toggleFrequency(e.target.value === "frequency")}>
              <option value="period">{t("tf.sinePeriod")}</option>
              <option value="frequency">{t("tf.sineFrequency")}</option>
            </select>
          </label>
          <div className="row">
            <NumberField label={byFrequency ? t("tf.sineFrequency") : t("tf.sinePeriod")} value={period} onChange={setPeriod} unit={byFrequency ? "Hz" : "s"} width={80} />
            <NumberField label={t("tf.sineAmplitude")} value={amplitude} onChange={setAmplitude} width={80} />
          </div>
          <div className="row">
            <NumberField label={t("tf.sineCycles")} value={cycles} onChange={setCycles} width={60} />
            <NumberField label={t("tf.sineSteps")} value={steps} onChange={setSteps} width={60} />
          </div>
          <div className="row">
            <NumberField label={t("tf.sinePhase")} value={phase} onChange={setPhase} unit="°" width={60} />
            <NumberField label={t("tf.sineRamp")} value={ramp} onChange={setRamp} width={60} />
            <NumberField label={t("tf.sineStart")} value={start} onChange={setStart} unit="s" width={60} />
          </div>
          <p className="hint">{t("tf.sineHint")}</p>
        </>
      )}
      {kind === "values" && (
        <>
          <NumberField label={t("tf.dt")} value={dt} onChange={setDt} unit="s" width={80} />
          <label className="field">
            <span className="field-label">{t("tf.values")}</span>
            <textarea aria-label={t("tf.values")} rows={8} cols={30} value={valuesText} onChange={(e) => setValuesText(e.target.value)} />
          </label>
        </>
      )}
      {kind === "points" && (
        <label className="field">
          <span className="field-label">{t("tf.points")}</span>
          <textarea aria-label={t("tf.points")} rows={8} cols={30} value={pointsText} onChange={(e) => setPointsText(e.target.value)} />
        </label>
      )}
      {kind === "file" && (
        <>
          <div className="row">
            <NumberField label={t("tf.file")} value={file} onChange={setFile} width={220} />
            <button onClick={() => void choose()}>{t("tf.choose")}</button>
          </div>
          <div className="row">
            <NumberField label={t("tf.skip")} value={skip} onChange={setSkip} width={50} />
            <label className="row">
              <span>{t("tf.columns")}</span>
              <select aria-label={t("tf.columns")} value={columns} onChange={(e) => setColumns(e.target.value as "values" | "time-value")}>
                <option value="values">{t("tf.columnsValues")}</option>
                <option value="time-value">{t("tf.columnsPairs")}</option>
              </select>
            </label>
          </div>
          <div className="row">
            {columns === "values" && <NumberField label={t("tf.dt")} value={dt} onChange={setDt} unit="s" width={80} />}
            <NumberField label={t("tf.count")} value={count} onChange={setCount} width={70} />
            <button onClick={() => void readFile()} disabled={!file}>
              {t("tf.read")}
            </button>
          </div>
          <label className="check">
            <input type="checkbox" aria-label={t("tf.keepCopy")} checked={keepCopy} disabled={browser} onChange={(e) => setKeepCopy(e.target.checked)} /> {t("tf.keepCopy")}
          </label>
          {read ? <p className="hint note">{t("tf.readCount", { n: functionPoints(read).length })}</p> : file ? <p className="hint note">{t("tf.notRead")}</p> : null}
          {notes.map((n, i) => (
            <p key={i} className="hint note">
              {n}
            </p>
          ))}
          <p className="hint">{t(browser ? "tf.fileHintBrowser" : "tf.fileHint")}</p>
        </>
      )}
      <PlotPanel label={t("tf.plot")} x={t("tf.time")} y={t("tf.value")} curves={[{ label: id || t("tf.new"), points: shown }]} width={360} height={180} />
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {fn ? t("dlg.apply") : t("dlg.add")}
        </button>
        {fn && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("timeFunction.delete", { id: fn.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}
