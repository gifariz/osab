// File, grid and joint dialogs: New Model, Edit Grid, Joint Coordinates, Check Model, About.

import { useEffect, useState, type MouseEvent } from "react";

import { messageText, LANGUAGES, t, type Key, type Lang } from "../../i18n";

import { deleteCaseResults, moveJoint, runAnalysis } from "../../actions";
import { isModal, modalOf } from "../../model/caseSet";
import { runCommand } from "../../commands/registry";
import { caseStatus } from "../../model/caseStatus";
import { isTimeEffectsWarning } from "../../model/creep";
import { checkModel } from "../../model/check";
import { BackendError, backend, type MemoryEstimate } from "../../ipc/backend";
import { addNode, combosNotRun, finishedCases, nodeById, runCaseIds, runsAnywayReasons, setDimension,
  setOnInstability } from "../../model/ops";
import { refusedIssue, usableGb } from "../../model/runChecks";
import { isStagedCase } from "../../model/stages";
import type { Dimension, SolverError } from "../../model/types";
import { DEFAULT_PREFS, SIZE_LIMITS, checkSizes, usePrefs, type ThemeChoice } from "../../state/prefs";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { UNIT_SYSTEMS, unitSystemOf, type UnitSystem } from "../../units/units";
import { VERSION } from "../../version";
import { statusText } from "../caseStatus";
import { Dialog, NumberField, parseNumber } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

/** The display unit system: SI, MKS or US. */
export function UnitSystemSelect(props: { value: UnitSystem; onChange(v: UnitSystem): void }) {
  return (
    <label className="row">
      <span>{t("units.label")}</span>
      <select aria-label={t("units.label")} value={props.value} onChange={(e) => props.onChange(e.target.value as UnitSystem)}>
        {UNIT_SYSTEMS.map((s) => (
          <option key={s} value={s}>
            {t(`units.${s}` as Key)}
          </option>
        ))}
      </select>
    </label>
  );
}

export function JointCoordsDialog() {
  const model = useStore((s) => s.model);
  const sel = useStore((s) => s.selection);
  const one = sel.nodes.length === 1 ? nodeById(model, sel.nodes[0]) : undefined;
  const U = useUnits();
  const [x, setX] = useState(U.show(one?.x ?? 0, "distance"));
  const [y, setY] = useState(U.show(one?.y ?? 0, "distance"));
  const [z, setZ] = useState(U.show(one?.z ?? 0, "distance"));
  const [error, setError] = useState("");
  const point = () => {
    const p = [U.read(x, "distance", true), U.read(y, "distance", true), U.read(z, "distance", true)];
    if (p.some((v) => v === null)) {
      setError(t("md2.coordsError"));
      return null;
    }
    return p as [number, number, number];
  };
  const add = () => {
    const p = point();
    if (!p) return;
    let id = "";
    const ok = useStore.getState().edit((m) => {
      const r = addNode(m, p, { free: true });
      id = r.id;
      return r.model;
    });
    if (ok) {
      useStore.getState().notify(t("md2.jointAdded", { id, p: p.map((v) => U.fmt(v, "distance")).join(", ") }));
      setError("");
    }
  };
  const move = async () => {
    const p = point();
    if (!p || !one) return;
    await moveJoint(one.id, p);
    close();
  };
  return (
    <Dialog
      title={t("md2.jointCoords")}
      buttons={
        <>
          <button className="primary" onClick={add}>
            {t("md2.addJoint")}
          </button>
          {one && <button onClick={move}>{t("md2.moveJoint", { id: one.id })}</button>}
          <button onClick={close}>{t("dlg.close")}</button>
        </>
      }
    >
      <p className="hint">
        {t("md2.coordsHint", { unit: U.label("distance") })}
        {one ? t("md2.coordsHintSelected", { id: one.id }) : ""}
      </p>
      <div className="field-row">
        <NumberField label="X" value={x} onChange={setX} width={90} />
        <NumberField label="Y" value={y} onChange={setY} width={90} />
        <NumberField label="Z" value={z} onChange={setZ} width={90} />
      </div>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

/** GB with two decimals, or three below 0.1. */
const gb = (v: number) => (v < 0.1 ? v.toFixed(3) : v.toFixed(2));

export function CheckDialog() {
  const model = useStore((s) => s.model);
  const checked = checkModel(model);
  // The analysis' memory need, worked out by the mesh step and the solver's plan (a model without errors), or why
  // not: the solver's refusal of the model is an error of its own (a run would stop with it).
  const [memory, setMemory] = useState<MemoryEstimate | SolverError | null>(null);
  const failed = memory && "kind" in memory ? memory : null;
  const refused = failed ? refusedIssue(failed) : null;
  const issues = refused ? [...checked, refused] : checked;
  const errors = issues.filter((i) => i.level === "error");
  const warnings = issues.filter((i) => i.level === "warning");
  useEffect(() => {
    if (checked.some((i) => i.level === "error") || !model.nodes.length) return;
    let live = true;
    backend.estimate(model).then(
      (e) => live && setMemory(e),
      (e) => live && setMemory(e instanceof BackendError ? e.report : { kind: "unknown", message: String(e) }),
    );
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [model]);
  return (
    <Dialog
      title={t("md2.checkModel")}
      buttons={
        <>
          {errors.length === 0 && (
            <button
              className="primary"
              onClick={() => {
                close();
                void runAnalysis(true);
              }}
            >
              {warnings.length ? t("md2.runAnyway") : t("md2.runAnalysis")}
            </button>
          )}
          <button onClick={close}>{t("dlg.close")}</button>
        </>
      }
    >
      {issues.length === 0 ? (
        <p>{t("md2.noProblems")}</p>
      ) : (
        <ul className="issues">
          {issues.map((i, k) => (
            <li key={k} className={i.level}>
              <b>{i.level === "error" ? t("md2.error") : i.level === "warning" ? t("md2.warning") : t("md2.note")}:</b> {messageText(i.message)}
            </li>
          ))}
        </ul>
      )}
      {issues.some((i) => i.nodes?.length || i.frames?.length) && <p className="hint note">{t("md2.shownRed")}</p>}
      {!errors.length && model.nodes.length > 0 && (
        <p className={memory && !("kind" in memory) && !memory.fits ? "warning" : "hint note"} data-testid="memory-estimate">
          {memory === null
            ? t("md2.memoryWorking")
            : "kind" in memory
              ? t("md2.memoryFailed", { why: memory.message })
              : !memory.fits
                ? t("md2.memoryTooBig", { need: gb(memory.needed), free: gb(memory.free ?? 0), usable: gb(usableGb(memory.free ?? 0)), n: memory.equations })
                : memory.free !== null
                  ? t("md2.memory", { need: gb(memory.needed), free: gb(memory.free), n: memory.equations })
                  : t("md2.memoryNoFree", { need: gb(memory.needed), n: memory.equations })}
          {memory && !("kind" in memory) && memory.note ? ` ${t("md2.memoryNote", { note: memory.note })}` : ""}
        </p>
      )}
    </Dialog>
  );
}

/** Analyze > Analysis Messages: the last run's notes and warnings (warnings marked), or why there are none. */
export function AnalysisMessagesDialog() {
  const results = useStore((s) => s.results);
  const messages = useStore((s) => s.messages);
  return (
    <Dialog title={t("am.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      {!results && !messages.length && <p className="hint note">{t("am.noRun")}</p>}
      {results && !messages.length && <p className="hint">{t("am.none")}</p>}
      {messages.length > 0 && (
        <ul className="messages analysis-messages" aria-label={t("am.title")}>
          {messages.map((m, i) => (
            <li key={i} className={/^warning\b/i.test(m) || isTimeEffectsWarning(m) ? "warning" : undefined}>
              {m}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

/**
 * Analyze > Run Log: the run log of the last run (its header, each phase and case as it ended, the notes and the
 * conditioning section), shown while the run goes and kept after it; saved as a text file (the desktop app also
 * writes it beside a saved model, as `<model>.log`).
 */
export function RunLogDialog() {
  const lines = useStore((s) => s.runLog);
  const dropped = useStore((s) => s.runLogDropped);
  const running = useStore((s) => s.running);
  const filePath = useStore((s) => s.filePath);
  const name = `${(filePath ?? "model").replace(/^.*[\\/]/, "").replace(/\.(osab|json)$/i, "")}.log`;
  const save = () => {
    const bytes = new TextEncoder().encode(lines.join("\n") + "\n");
    backend.saveFile(name, bytes, { name: t("rl.fileType"), extensions: ["log"] }).catch((e) => useStore.getState().notify(e instanceof Error ? e.message : String(e), "error"));
  };
  return (
    <Dialog
      title={t("rl.title")}
      wide
      buttons={
        <>
          <button onClick={save} disabled={!lines.length}>
            {t("rl.save")}
          </button>
          <button onClick={close}>{t("dlg.close")}</button>
        </>
      }
    >
      {!lines.length && <p className="hint note">{running ? t("rl.waiting") : t("rl.none")}</p>}
      {dropped > 0 && (
        <p className="hint" data-testid="run-log-truncated">
          {backend.kind === "desktop"
            ? t("rl.truncatedDesktop", { shown: lines.length, dropped, file: name })
            : t("rl.truncatedBrowser", { shown: lines.length, dropped })}
        </p>
      )}
      {lines.length > 0 && (
        <pre className="run-log" aria-label={t("rl.title")}>
          {lines.join("\n")}
        </pre>
      )}
      {backend.kind === "desktop" && dropped === 0 && <p className="hint">{t("rl.beside")}</p>}
    </Dialog>
  );
}

export function AboutDialog() {
  return (
    <Dialog title={t("md2.about")} buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <p>{t("md2.aboutLine1", { name: "OSAB", version: VERSION })}</p>
      <p>{t("md2.aboutWarning")}</p>
      <p className="hint note">{t("md2.aboutLicense")}</p>
    </Dialog>
  );
}

export function AnalysisOptionsDialog() {
  const model = useStore((s) => s.model);
  const [dim, setDim] = useState<Dimension>(model.dimension);
  const [stop, setStop] = useState(model.on_instability === "stop");
  const savedRestart = usePrefs.getState().restartEveryMin;
  const [restartText, setRestartText] = useState(savedRestart === null ? "" : String(savedRestart));
  const [error, setError] = useState("");
  const ok = () => {
    const trimmed = restartText.trim();
    let restartEveryMin: number | null = null;
    if (trimmed !== "") {
      const n = parseNumber(trimmed);
      if (n === null || !(n > 0)) return setError(t("md2.restartEveryError"));
      restartEveryMin = n;
    }
    if (restartEveryMin !== savedRestart) usePrefs.getState().set({ restartEveryMin });
    if (dim === model.dimension && stop === (model.on_instability === "stop")) return close();
    const edit = (m: typeof model) => setOnInstability(setDimension(m, dim), stop ? "stop" : "continue");
    if (useStore.getState().edit(edit)) close();
  };
  return (
    <Dialog
      title={t("md2.analysisOptions")}
      buttons={
        <>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <p>{t("md2.activeDof")}</p>
      <div className="radio-list">
        {(
          [
            ["3D", "md2.space"],
            ["2D", "md2.plane"],
            ["grid", "md2.grid"],
            ["gravity", "md2.gravity"],
          ] as [Dimension, Key][]
        ).map(([d, label]) => (
          <label key={d}>
            <input type="radio" name="dof" checked={dim === d} onChange={() => setDim(d)} /> {t(label)}
          </label>
        ))}
      </div>
      <p className="hint">{t("md2.planeHint")}</p>
      <p className="hint">{t("md2.planeGridHint")}</p>
      <p>{t("md2.instability")}</p>
      <div className="radio-list">
        <label>
          <input type="radio" name="instability" checked={!stop} onChange={() => setStop(false)} /> {t("md2.instabilityContinue")}
        </label>
        <label>
          <input type="radio" name="instability" checked={stop} onChange={() => setStop(true)} /> {t("md2.instabilityStop")}
        </label>
      </div>
      <NumberField label={t("md2.restartEvery")} value={restartText} onChange={setRestartText} unit={t("md2.minutes")} width={90} />
      <p className="hint">{backend.kind === "desktop" ? t("md2.restartEveryHint") : t("md2.restartEveryBrowser")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

/**
 * Analyze > Load Cases to Run: which cases a run includes, each case's status, and deleting a case's
 * results. Rows are selected by clicking (Ctrl adds, Shift takes a range); the buttons act on them.
 * OK keeps the settings, Run Now keeps them and runs; deleted results are gone either way.
 */
export function RunCasesDialog() {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const ids = runCaseIds(model);
  const done = finishedCases(model, results);
  const [off, setOff] = useState<string[]>(() => (model.not_run ?? []).filter((id) => ids.includes(id)));
  const [picked, setPicked] = useState<string[]>([]);
  const [anchor, setAnchor] = useState<string | null>(null);
  const type = (id: string) => {
    if (isModal(model, id)) return t("lc.type.modal");
    if (model.spectrum_cases?.some((c) => c.id === id)) return t("lc.type.spectrum");
    const lc = model.load_cases.find((c) => c.id === id);
    return t(isStagedCase(lc) ? "lc.type.stages" : lc?.nonlinear ? "lc.type.nonlinear" : "lc.type.static");
  };
  const toggle = (id: string, run: boolean) => setOff((o) => (run ? o.filter((x) => x !== id) : [...o, id]));
  /** All of `list` to run, or (when all of them run) none of them. */
  const flip = (list: string[]) => setOff((o) => (list.some((id) => o.includes(id)) ? o.filter((id) => !list.includes(id)) : [...new Set([...o, ...list])]));
  const pick = (id: string, e: MouseEvent) => {
    if (e.shiftKey && anchor) {
      const [i, j] = [ids.indexOf(anchor), ids.indexOf(id)].sort((x, y) => x - y);
      const range = ids.slice(i, j + 1);
      setPicked((p) => (e.ctrlKey || e.metaKey ? [...new Set([...p, ...range])] : range));
      return;
    }
    setAnchor(id);
    setPicked((p) => (e.ctrlKey || e.metaKey ? (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]) : [id]));
  };
  // Cases set not to run that still run because a running case needs them (modal, static start/stiffness, cracked).
  const anyway = runsAnywayReasons(model, off);
  const modalAnyway = [...new Set((model.spectrum_cases ?? []).filter((c) => !off.includes(c.id)).flatMap((c) => modalOf(model, c)?.id ?? []))].filter((id) => off.includes(id));
  const combos = combosNotRun(model, off);
  const keep = () => runCommand("settings.notRun", { cases: off });
  const ok = () => {
    if (keep()) close();
  };
  const runNow = () => {
    if (!keep()) return;
    close();
    void runAnalysis();
  };
  const runFromStart = () => {
    if (!keep()) return;
    close();
    void runAnalysis(false, false, true);
  };
  return (
    <Dialog
      title={t("rc.title")}
      buttons={
        <>
          <button onClick={runNow}>{t("rc.runNow")}</button>
          <button onClick={runFromStart}>{t("rc.runFromStart")}</button>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <table className="data combo-rows run-cases">
        <thead>
          <tr>
            <th>{t("rc.case")}</th>
            <th>{t("rc.type")}</th>
            <th>{t("rc.status")}</th>
            <th>{t("rc.run")}</th>
          </tr>
        </thead>
        <tbody>
          {ids.map((id) => {
            const neededBy = anyway.get(id);
            return (
              <tr key={id} aria-selected={picked.includes(id)} className={picked.includes(id) ? "picked" : undefined} onClick={(e) => pick(id, e)}>
                <td>{id}</td>
                <td>{type(id)}</td>
                <td>{statusText(caseStatus(model, results, id))}</td>
                <td>
                  <input
                    type="checkbox"
                    aria-label={t("rc.runCase", { id })}
                    checked={!off.includes(id)}
                    onClick={(e) => e.stopPropagation()}
                    onChange={(e) => toggle(id, e.target.checked)}
                  />
                  {neededBy && <span className="hint note"> {t("rc.runsAnywayFor", { list: neededBy.join(", ") })}</span>}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="row">
        <button disabled={!picked.length} onClick={() => flip(picked)}>
          {t("rc.flipPicked")}
        </button>
        <button disabled={!picked.some((id) => done.has(id))} onClick={() => void deleteCaseResults(picked)}>
          {t("rc.deletePicked")}
        </button>
        <button onClick={() => flip(ids)}>{t("rc.flipAll")}</button>
        <button disabled={!done.size} onClick={() => void deleteCaseResults(ids)}>
          {t("rc.deleteAll")}
        </button>
      </div>
      <p className="hint">{t("rc.pickHint")}</p>
      {modalAnyway.length > 0 && <p className="hint note">{t("rc.modalAnyway", { id: modalAnyway.join(", ") })}</p>}
      {combos.length > 0 && <p className="hint note">{t("rc.combos", { list: combos.join(", ") })}</p>}
    </Dialog>
  );
}

export function PreferencesDialog() {
  const snapMm = usePrefs((p) => p.snapMm);
  const [text, setText] = useState(String(snapMm));
  const [lang, setLang] = useState<Lang>(usePrefs.getState().lang);
  const [theme, setTheme] = useState<ThemeChoice>(usePrefs.getState().theme);
  const [units, setUnits] = useState<UnitSystem>(() => unitSystemOf(useStore.getState().model.gui?.units));
  // Sizes as texts: smallest and largest text, joint dot, line, symbol.
  const sizeTexts = (z: typeof DEFAULT_PREFS.sizes) => [...z.text, z.joint, z.line, z.symbol].map(String);
  const [sizes, setSizes] = useState<string[]>(() => sizeTexts(usePrefs.getState().sizes));
  const setSize = (i: number) => (v: string) => setSizes((s) => s.map((x, k) => (k === i ? v : x)));
  const [error, setError] = useState("");
  const [storeDerived, setStoreDerived] = useState(usePrefs.getState().storeDerived);
  const ok = () => {
    const v = parseNumber(text);
    if (v === null || !(v > 0)) return setError(t("md2.snapError"));
    const n = sizes.map((x) => parseNumber(x) ?? NaN);
    const drawSizes = checkSizes({ text: [n[0], n[1]], joint: n[2], line: n[3], symbol: n[4] });
    const L = SIZE_LIMITS;
    if (!drawSizes) return setError(t("md2.sizesError", { t0: L.text[0], t1: L.text[1], j0: L.joint[0], j1: L.joint[1], l0: L.line[0], l1: L.line[1], s0: L.symbol[0], s1: L.symbol[1] }));
    usePrefs.getState().set({ snapMm: v, lang, theme, sizes: drawSizes, storeDerived });
    runCommand("settings.units", { system: units });
    close();
  };
  return (
    <Dialog
      title={t("md2.preferences")}
      buttons={
        <>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <label className="row">
        <span>{t("md2.language")}</span>
        <select aria-label={t("md2.language")} value={lang} onChange={(e) => setLang(e.target.value as Lang)}>
          {LANGUAGES.map((l) => (
            <option key={l.code} value={l.code}>
              {l.name}
            </option>
          ))}
        </select>
      </label>
      <p className="hint">{t("md2.languageHint")}</p>
      <label className="row">
        <span>{t("md2.theme")}</span>
        <select aria-label={t("md2.theme")} value={theme} onChange={(e) => setTheme(e.target.value as ThemeChoice)}>
          <option value="system">{t("md2.themeSystem")}</option>
          <option value="light">{t("md2.themeLight")}</option>
          <option value="dark">{t("md2.themeDark")}</option>
        </select>
      </label>
      <UnitSystemSelect value={units} onChange={setUnits} />
      <p className="hint">{t("units.hint")}</p>
      <NumberField label={t("md2.snap")} value={text} onChange={setText} unit="mm" width={90} />
      <p className="hint">{t("md2.snapHint", { mm: DEFAULT_PREFS.snapMm })}</p>
      <label className="check">
        <input type="checkbox" checked={storeDerived} onChange={(e) => setStoreDerived(e.target.checked)} />
        {t("md2.storeDerived")}
      </label>
      <p className="hint">{t("md2.storeDerivedHint")}</p>
      <h4>{t("md2.graphics")}</h4>
      <NumberField label={t("md2.textMin")} value={sizes[0]} onChange={setSize(0)} unit="px" width={60} />
      <NumberField label={t("md2.textMax")} value={sizes[1]} onChange={setSize(1)} unit="px" width={60} />
      <NumberField label={t("md2.jointSize")} value={sizes[2]} onChange={setSize(2)} unit="px" width={60} />
      <NumberField label={t("md2.lineWidth")} value={sizes[3]} onChange={setSize(3)} unit="px" width={60} />
      <NumberField label={t("md2.symbolSize")} value={sizes[4]} onChange={setSize(4)} unit="px" width={60} />
      <p className="hint">{t("md2.sizesHint")}</p>
      <button onClick={() => setSizes(sizeTexts(DEFAULT_PREFS.sizes))}>{t("md2.sizesDefault")}</button>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
