import { useState } from "react";

import { t, tn, type Key } from "../../i18n";
import { COMPONENTS, SHELL_VIEWS, type Component, type ShellView } from "../../model/types";
import { modalResultsFor, modalResultsOf } from "../../model/caseSet";
import { caseOf, crackedBars, isLargeDisplacementCase, swingable } from "../../scene/buildResultsScene";
import { fmt } from "../../scene/format";
import { frameQuantity, shellQuantity } from "../../units/format";
import type { Quantity } from "../../units/units";
import { useUnits } from "../../units/useUnits";
import { useStore, type DisplayMode } from "../../state/store";
import { isDeformedMode, type HingeBandSource } from "../../state/slices/display";
import { usePrefs } from "../../state/prefs";
import { judged } from "../../model/equilibrium";
import { caseStatus } from "../../model/caseStatus";
import { statusText } from "../caseStatus";
import { ResultCasePicker } from "../ResultCasePicker";
import { playable } from "../../model/historyPlayback";
import { HistoryPlayback } from "./HistoryPlayback";
import { accStatusLabel } from "../../scene/acceptanceWords";

export function DisplayPanel() {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const display = useStore((s) => s.display);
  const setDisplay = useStore((s) => s.setDisplay);
  const acceptance = useStore((s) => s.acceptance);
  const messages = useStore((s) => s.messages);
  const showUndeformed = usePrefs((p) => p.showUndeformed);
  const cubicCurve = usePrefs((p) => p.cubicCurve);
  const U = useUnits();
  const c = results ? caseOf(results, display.caseId) : undefined;
  const largeDeformed = display.mode === "deformed" && isLargeDisplacementCase(model, c?.id ?? display.caseId);
  // Show values: the view's, and the choice kept for new windows.
  const showValues = (on: boolean) => {
    setDisplay({ showValues: on });
    usePrefs.getState().set({ showValues: on });
  };
  const hasShells = !!results?.cases.some((rc) => rc.shells?.length || rc.has_shells);
  const hasHingesOrBands =
    model.frames.some((f) => !!f.hinges?.length) ||
    (model.link_properties ?? []).some((p) => p.nonlinear && Object.values(p.nonlinear).some((l) => "limits" in l && !!l.limits && Object.keys(l.limits).length > 0)) ||
    model.materials.some((mat) => mat.nonlinear?.limits && Object.keys(mat.nonlinear.limits).length > 0) ||
    !!acceptance?.bands?.length;
  const modes: [DisplayMode, Key][] = [
    ["model", "side.modeModel"],
    ["deformed", "side.modeDeformed"],
    ["forces", "side.modeForces"],
    ...(hasShells ? ([["shells", "side.modeShells"]] as [DisplayMode, Key][]) : []),
    ...((hasShells || !!model.cracking?.crack_beams) && model.load_cases.some((lc) => lc.cracked)
      ? ([["cracked", "side.modeCracked"]] as [DisplayMode, Key][])
      : []),
    ["reactions", "side.modeReactions"],
    ...(hasHingesOrBands ? ([["hinges", "side.modeHinges"]] as [DisplayMode, Key][]) : []),
    ...(results?.cases.some((rc) => rc.lateral_loads?.length) ? ([["lateral", "side.modeLateral"]] as [DisplayMode, Key][]) : []),
    ...(results?.modal ? ([["modes", "side.modeModes"]] as [DisplayMode, Key][]) : []),
    ...(results?.buckling?.length ? ([["buckling", "side.modeBuckling"]] as [DisplayMode, Key][]) : []),
  ];
  const shellUnit = (v: ShellView) => U.label(shellQuantity(v));
  const unit = (comp: Component) => U.label(frameQuantity(comp));
  return (
    <>
      {results && (
        <section className="panel">
          {display.mode !== "modes" && display.mode !== "buckling" && <ResultCasePicker results={results} />}
          <div className="radio-list">
            {modes.map(([m, label]) => (
              <label key={m}>
                <input type="radio" name="display-mode" checked={display.mode === m} onChange={() => setDisplay({ mode: m })} /> {t(label)}
              </label>
            ))}
          </div>
          {display.mode === "hinges" && !!acceptance?.bands?.length && (
            <label className="row">
              <span>{t("side.hingeSource")}</span>
              <select
                aria-label={t("side.hingeSource")}
                data-testid="hinge-band-select"
                value={display.hingeBand ? JSON.stringify(display.hingeBand) : ""}
                onChange={(e) => setDisplay({ hingeBand: e.target.value ? (JSON.parse(e.target.value) as HingeBandSource) : null })}
              >
                <option value="">{t("hinge.sourceCase")}</option>
                {acceptance.bands.flatMap((rs) => {
                  if (rs.status !== "ok") {
                    const val = JSON.stringify({ over: rs.over, stat: "mean" } satisfies HingeBandSource);
                    return [<option key={val} value={val}>{`${rs.over} (${accStatusLabel(rs.status)})`}</option>];
                  }
                  const stats: ("mean" | "max")[] = [];
                  const recs: string[] = [];
                  for (const cb of rs.components ?? []) {
                    for (const sb of cb.set) {
                      if (!stats.includes(sb.statistic)) stats.push(sb.statistic);
                    }
                    for (const rb of cb.records) {
                      if (!recs.includes(rb.case)) recs.push(rb.case);
                    }
                  }
                  const statOpts = (["mean", "max"] as const)
                    .filter((s) => stats.includes(s))
                    .map((s) => {
                      const val = JSON.stringify({ over: rs.over, stat: s } satisfies HingeBandSource);
                      const label = `${rs.over} — ${t(s === "mean" ? "acc.stat.mean" : "acc.stat.max")}`;
                      return <option key={val} value={val}>{label}</option>;
                    });
                  const recOpts = recs.map((rid) => {
                    const val = JSON.stringify({ over: rs.over, record: rid } satisfies HingeBandSource);
                    return <option key={val} value={val}>{`${rs.over} — ${rid}`}</option>;
                  });
                  return [...statOpts, ...recOpts];
                })}
              </select>
            </label>
          )}
          {display.mode === "forces" && (
            <>
              <label className="row">
                <span>{t("side.component")}</span>
                <select aria-label={t("side.forceComponent")} value={display.component} onChange={(e) => setDisplay({ component: e.target.value as Component })}>
                  {COMPONENTS.map((k) => (
                    <option key={k} value={k}>
                      {t(`comp.${k}` as Key)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="check">
                <input type="checkbox" checked={display.showValues} onChange={(e) => showValues(e.target.checked)} /> {t("side.showValues")}
              </label>
              <p className="hint note">{t("side.units", { unit: unit(display.component) })}</p>
              <p className="hint">{t("side.forcesHint")}</p>
            </>
          )}
          {display.mode === "shells" && (
            <>
              <label className="row">
                <span>{t("side.component")}</span>
                <select aria-label={t("side.shellComponent")} value={display.shellComponent} onChange={(e) => setDisplay({ shellComponent: e.target.value as ShellView, contourRange: null })}>
                  {SHELL_VIEWS.map((k) => (
                    <option key={k} value={k}>
                      {t(`shell.${k}` as Key)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="check">
                <input type="checkbox" checked={display.averaged} onChange={(e) => setDisplay({ averaged: e.target.checked })} /> {t("side.averaged")}
              </label>
              <label className="check">
                <input type="checkbox" checked={display.showValues} onChange={(e) => showValues(e.target.checked)} /> {t("side.showValues")}
              </label>
              <ContourRangeField key={display.shellComponent} quantity={shellQuantity(display.shellComponent)} range={display.contourRange} onChange={(contourRange) => setDisplay({ contourRange })} />
              <p className="hint note">{t("side.units", { unit: shellUnit(display.shellComponent) })}</p>
              <p className="hint">{t("side.shellHint")}</p>
            </>
          )}
          {display.mode === "cracked" && (
            <>
              {(display.crackedShow === "factors" || !results || crackedBars(results, display.crackedOf) === "floors") && (
              <label className="row">
                <span>{t("side.crackedDir")}</span>
                <select aria-label={t("side.crackedDir")} value={display.crackedDir} onChange={(e) => setDisplay({ crackedDir: e.target.value as "m11" | "m22", contourRange: null })}>
                  <option value="m11">{t("side.crackedDir1")}</option>
                  <option value="m22">{t("side.crackedDir2")}</option>
                </select>
              </label>
              )}
              {!!results && (!!results.slab_design?.length || !!results.beam_design?.length) && (
                <label className="row">
                  <span>{t("side.crackedShow")}</span>
                  <select aria-label={t("side.crackedShow")} value={display.crackedShow} onChange={(e) => setDisplay({ crackedShow: e.target.value as "factors" | "bottom" | "top", contourRange: null })}>
                    <option value="factors">{t("side.crackedShowFactors")}</option>
                    {crackedBars(results, display.crackedOf) === "beams" ? (
                      <>
                        <option value="bottom">{t(U.system === "US" ? "side.crackedShowBottomBeamsUs" : "side.crackedShowBottomBeams")}</option>
                        <option value="top">{t(U.system === "US" ? "side.crackedShowTopBeamsUs" : "side.crackedShowTopBeams")}</option>
                      </>
                    ) : (
                      <>
                        <option value="bottom">{t(U.system === "US" ? "side.crackedShowBottomUs" : "side.crackedShowBottom")}</option>
                        <option value="top">{t(U.system === "US" ? "side.crackedShowTopUs" : "side.crackedShowTop")}</option>
                      </>
                    )}
                  </select>
                </label>
              )}
              {display.crackedShow !== "factors" && !!results?.slab_design?.length && !!results.beam_design?.length && (
                <label className="row">
                  <span>{t("side.crackedOf")}</span>
                  <select aria-label={t("side.crackedOf")} value={display.crackedOf} onChange={(e) => setDisplay({ crackedOf: e.target.value as "floors" | "beams", contourRange: null })}>
                    <option value="floors">{t("side.crackedOfFloors")}</option>
                    <option value="beams">{t("side.crackedOfBeams")}</option>
                  </select>
                </label>
              )}
              <label className="check">
                <input type="checkbox" checked={display.showValues} onChange={(e) => setDisplay({ showValues: e.target.checked })} /> {t(display.crackedShow === "factors" ? "side.crackedLowest" : "side.crackedLargest")}
              </label>
              {c && !c.pending && !c.cracked?.length && !c.cracked_beams?.length && <p className="hint note">{t("side.notCracked")}</p>}
              <p className="hint">{t(display.crackedShow !== "factors" && results && crackedBars(results, display.crackedOf) === "beams" ? "side.beamBarsHint" : "side.crackedHint")}</p>
            </>
          )}
          {display.mode === "modes" && results?.modal && (
            <>
              {modalResultsOf(results).length > 1 && (
                <label className="row">
                  <span>{t("side.modeCase")}</span>
                  <select aria-label={t("side.modeCase")} value={modalResultsFor(results, display.modeCase)?.id} onChange={(e) => setDisplay({ modeCase: e.target.value === results.modal!.id ? null : e.target.value, modeNumber: 1 })}>
                    {modalResultsOf(results).map((mr) => {
                      const s = caseStatus(model, results, mr.id);
                      return (
                        <option key={mr.id} value={mr.id}>
                          {s.kind === "finished" ? mr.id : `${mr.id} (${statusText(s)})`}
                        </option>
                      );
                    })}
                  </select>
                </label>
              )}
              <label className="row">
                <span>{t("side.mode")}</span>
                <select aria-label={t("side.modeSelect")} value={display.modeNumber} onChange={(e) => setDisplay({ modeNumber: Number(e.target.value) })}>
                  {(modalResultsFor(results, display.modeCase) ?? results.modal).modes.map((md) => (
                    <option key={md.mode} value={md.mode}>
                      {md.static_mode ? t("side.modeStatic", { n: md.mode }) : t("side.modeOption", { n: md.mode, T: fmt(md.period, 0, 4) })}
                    </option>
                  ))}
                </select>
              </label>
              <label className="check">
                <input type="checkbox" checked={display.animate} onChange={(e) => setDisplay({ animate: e.target.checked })} /> {t("side.animate")}
              </label>
            </>
          )}
          {display.mode === "buckling" && results.buckling?.length && (
            <>
              <label className="row">
                <span>{t("side.bucklingCase")}</span>
                <select aria-label={t("side.bucklingCase")} value={display.bucklingCase ?? results.buckling[0].id} onChange={(e) => setDisplay({ bucklingCase: e.target.value, bucklingMode: 1 })}>
                  {results.buckling.map((b) => {
                    const s = caseStatus(model, results, b.id);
                    return (
                      <option key={b.id} value={b.id}>
                        {s.kind === "finished" ? b.id : `${b.id} (${statusText(s)})`}
                      </option>
                    );
                  })}
                </select>
              </label>
              <label className="row">
                <span>{t("side.mode")}</span>
                <select aria-label={t("side.bucklingMode")} value={display.bucklingMode} onChange={(e) => setDisplay({ bucklingMode: Number(e.target.value) })}>
                  {(results.buckling.find((b) => b.id === display.bucklingCase) ?? results.buckling[0]).modes.map((md) => (
                    <option key={md.mode} value={md.mode}>
                      {t("side.bucklingOption", { n: md.mode, f: fmt(md.factor, 0, 4) })}
                    </option>
                  ))}
                </select>
              </label>
              <label className="check">
                <input type="checkbox" checked={display.animate} onChange={(e) => setDisplay({ animate: e.target.checked })} /> {t("side.animate")}
              </label>
              <p className="hint">{t("side.bucklingHint")}</p>
            </>
          )}
          {/* Area contours: a deformed shape's displacements, or a mode's or buckled shape's own values. */}
          {(display.mode === "deformed" || display.mode === "modes" || display.mode === "buckling") && useStore.getState().model.areas.length > 0 && (
            <>
              <label className="row">
                <span>{t("side.deformedContour")}</span>
                <select aria-label={t("side.deformedContour")} value={display.deformedContour} onChange={(e) => setDisplay({ deformedContour: e.target.value as typeof display.deformedContour, contourRange: null })}>
                  <option value="none">{t("side.contourNone")}</option>
                  {(["U", "UX", "UY", "UZ"] as const).map((k) => (
                    <option key={k} value={k}>
                      {t(`side.contour.${k}` as Key)}
                    </option>
                  ))}
                </select>
              </label>
              {display.deformedContour !== "none" && (
                <ContourRangeField key={`${display.mode}|${display.deformedContour}`} quantity={display.mode === "deformed" ? "displacement" : null} range={display.contourRange} onChange={(contourRange) => setDisplay({ contourRange })} />
              )}
              {display.deformedContour !== "none" && display.mode !== "deformed" && <p className="hint">{t("side.shapeContourHint")}</p>}
            </>
          )}
          {(display.mode === "deformed" || display.mode === "forces" || display.mode === "modes" || display.mode === "buckling") && (
            <ScaleField scale={display.scale} onChange={(scale) => setDisplay({ scale })} />
          )}
          {isDeformedMode(display.mode) && (
            <label className="check">
              <input type="checkbox" checked={showUndeformed} onChange={(e) => usePrefs.getState().set({ showUndeformed: e.target.checked })} /> {t("side.showUndeformed")}
            </label>
          )}
          {isDeformedMode(display.mode) && (
            <label className="check">
              <input
                type="checkbox"
                checked={!largeDeformed && cubicCurve}
                disabled={largeDeformed}
                onChange={(e) => usePrefs.getState().set({ cubicCurve: e.target.checked })}
              />{" "}
              {t("side.cubicCurve")}
            </label>
          )}
          {isDeformedMode(display.mode) && largeDeformed && <p className="hint">{t("side.cubicCurveLargeHint")}</p>}
          {isDeformedMode(display.mode) && !largeDeformed && cubicCurve && <p className="hint">{t("side.cubicCurveHint")}</p>}
          {/* A deformed shape swings as a mode shape does, when it is one shape; a history case plays its steps. */}
          {display.mode === "deformed" &&
            (swingable(c) || playable(c) ? (
              <>
                <label className="check">
                  <input type="checkbox" checked={display.animateDeformed} onChange={(e) => setDisplay({ animateDeformed: e.target.checked })} /> {t("side.animate")}
                </label>
                {playable(c) && display.animateDeformed && <HistoryPlayback />}
              </>
            ) : (
              c && <p className="hint note">{t("side.noAnimate")}</p>
            ))}
          {display.mode === "reactions" && (
            <div className="reaction-components" role="group" aria-label={t("side.reactionComponents")}>
              <span>{t("side.reactionComponents")}</span>
              {["FX", "FY", "FZ", "MX", "MY", "MZ"].map((k) => (
                <label key={k} className="check">
                  <input
                    type="checkbox"
                    aria-label={k}
                    checked={display.reactionComponents.includes(k)}
                    onChange={(e) => setDisplay({ reactionComponents: e.target.checked ? [...display.reactionComponents, k] : display.reactionComponents.filter((x) => x !== k) })}
                  />{" "}
                  {k}
                </label>
              ))}
            </div>
          )}
          {display.mode === "lateral" && (
            <>
              {c && !c.lateral_loads?.length && <p className="hint note">{t("side.noLateral")}</p>}
              <p className="hint">{t("side.lateralHint")}</p>
            </>
          )}
          {c?.equilibrium &&
            (() => {
              const eq = judged(c.equilibrium);
              return (
                <>
                  <p className={eq.ok ? "ok" : "bad"}>
                    {t(eq.ok ? "side.equilibriumOk" : "side.equilibriumBad", {
                      error: eq.error.toExponential(1),
                      residual: eq.residual.toExponential(1),
                      limit: eq.limit.toExponential(),
                    })}
                  </p>
                  {eq.amplified !== null && <p className="hint note">{t("side.equilibriumAmplified", { times: eq.amplified.toExponential(1) })}</p>}
                </>
              );
            })()}
        </section>
      )}
      {/* The run's messages are in their own window (Analyze > Analysis Messages); here only how many. */}
      {messages.length > 0 && (
        <section className="panel">
          <p className="hint note">
            {tn("side.messagesCount", messages.length)}{" "}
            <button onClick={() => useStore.getState().openDialog("analysisMessages")}>{t("side.showMessages")}</button>
          </p>
        </section>
      )}
    </>
  );
}

/**
 * The scale of deformed shapes and diagrams: Auto (the automatic size), or a number that multiplies it.
 */
function ScaleField({ scale, onChange }: { scale: number; onChange(v: number): void }) {
  const [auto, setAuto] = useState(scale === 1);
  const [text, setText] = useState(String(scale));
  const apply = (v: string) => {
    setText(v);
    const x = Number(v);
    if (v.trim() !== "" && Number.isFinite(x) && x > 0) onChange(x);
  };
  return (
    <label className="row">
      <span>{t("side.scale")}</span>
      <input
        type="checkbox"
        aria-label={t("side.scaleAuto")}
        checked={auto}
        onChange={(e) => {
          setAuto(e.target.checked);
          if (e.target.checked) {
            setText("1");
            onChange(1);
          }
        }}
      />
      <span>{t("side.scaleAuto")}</span>
      <input aria-label={t("side.displayScale")} value={auto ? "1" : text} disabled={auto} onChange={(e) => apply(e.target.value)} style={{ width: 56 }} />
      <span className="scale-value">{t("side.scaleTimes")}</span>
    </label>
  );
}

/** The colour range of contours: Auto (the values shown), or a minimum and a maximum in display units. */
function ContourRangeField({ quantity: q, range, onChange }: { quantity: Quantity | null; range: { min: number; max: number } | null; onChange(v: { min: number; max: number } | null): void }) {
  const U = useUnits();
  // No quantity: plain numbers (a mode's shape values), read and shown as they are (a ratio's unit has factor 1).
  const quantity: Quantity = q ?? "strain";
  const [auto, setAuto] = useState(range === null);
  const bound = (value: number | null, text = U.show(value ?? undefined, quantity)) =>
    ({ value, text, system: U.system });
  const [bounds, setBounds] = useState(() => ({ min: bound(range?.min ?? null), max: bound(range?.max ?? null) }));
  const show = (b: typeof bounds.min) => b.system === U.system ? b.text : U.show(b.value ?? undefined, quantity);
  const apply = ({ min, max }: typeof bounds) => {
    if (min.value !== null && max.value !== null && max.value > min.value) onChange({ min: min.value, max: max.value });
  };
  const change = (end: "min" | "max", text: string) => {
    const next = { ...bounds, [end]: bound(U.read(text, quantity), text) };
    setBounds(next);
    apply(next);
  };
  return (
    <div className="contour-range">
      <label className="check">
        <input
          type="checkbox"
          aria-label={t("side.rangeAuto")}
          checked={auto}
          onChange={(e) => {
            setAuto(e.target.checked);
            if (e.target.checked) onChange(null);
            else apply(bounds);
          }}
        />{" "}
        {t("side.rangeAuto")}
      </label>
      <label className="row">
        <span>{t("side.rangeMin")}</span>
        <input aria-label={t("side.rangeMin")} value={show(bounds.min)} disabled={auto} onChange={(e) => change("min", e.target.value)} style={{ width: 70 }} />
      </label>
      <label className="row">
        <span>{t("side.rangeMax")}</span>
        <input aria-label={t("side.rangeMax")} value={show(bounds.max)} disabled={auto} onChange={(e) => change("max", e.target.value)} style={{ width: 70 }} />
      </label>
    </div>
  );
}
