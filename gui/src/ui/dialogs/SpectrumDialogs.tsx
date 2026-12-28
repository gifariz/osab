// Define > Response Spectrum Functions (user tables and the code spectra of ASCE 7-16, ASCE 7-22 and KDS 41 17 00,
// with a plot) and the response spectrum case form of Define > Load Cases.

import { useEffect, useState } from "react";

import { t, type Key } from "../../i18n";
import { backend, BackendError, type SpectrumPoints } from "../../ipc/backend";
import { DEFAULT_MODES, G, deleteSpectrumCase, deleteSpectrumFunction, setSpectrumCase, setSpectrumFunction } from "../../model/spectrum";
import {
  ASCE722_SITE_CLASSES,
  DIRECTIONAL_COMBINATIONS,
  KDS_SITES,
  KDS_ZONES,
  MODAL_COMBINATIONS,
  SITE_CLASSES,
  SPECTRUM_DIRS,
  type Asce716,
  type Asce722Spectrum,
  type Kds41Spectrum,
  type SpectrumCase,
  type SpectrumFunction,
  type SpectrumLoad,
} from "../../model/types";
import { firstModal, modalIds } from "../../model/caseSet";
import { inputNumber } from "../../units/numbers";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";

const close = () => useStore.getState().openDialog(null);

export function SpectrumFunctionsDialog() {
  const model = useStore((s) => s.model);
  const list = model.spectrum_functions ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  const current = list.find((f) => f.id === selected);
  return (
    <Dialog title={t("rs.functions")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("rs.functionsList")} items={list.map((f) => f.id)} selected={selected} onSelect={setSelected} />
        <FunctionForm key={selected ?? "(new)"} fn={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

/** Table rows as typed: one "period value" pair per line (spaces, tabs or a comma between). */
const pointsText = (p: [number, number][]) => p.map(([x, v]) => `${inputNumber(x)}\t${inputNumber(v)}`).join("\n");

function readPoints(text: string): [number, number][] | null {
  const out: [number, number][] = [];
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const parts = line.trim().split(/[\s,;]+/);
    if (parts.length !== 2) return null;
    const [x, v] = parts.map(Number);
    if (!Number.isFinite(x) || !Number.isFinite(v)) return null;
    out.push([x, v]);
  }
  return out;
}

/** A starting table: a typical design spectrum shape, in g. */
const STARTER: [number, number][] = [
  [0, 0.4],
  [0.1, 1],
  [0.5, 1],
  [1, 0.5],
  [2, 0.25],
  [4, 0.125],
];

type FunctionKind = "table" | "asce" | "asce22" | "kds";
const KIND_LABELS: Record<FunctionKind, Key> = { table: "rs.kind.table", asce: "rs.kind.asce", asce22: "rs.kind.asce22", kds: "rs.kind.kds" };
const HINTS: Record<FunctionKind, Key> = { table: "rs.tableHint", asce: "rs.asceHint", asce22: "rs.asce22Hint", kds: "rs.kdsHint" };
type KdsInput = "zone" | "s" | "values";

const kindOf = (fn?: SpectrumFunction): FunctionKind => (fn?.asce7_16 ? "asce" : fn?.asce7_22 ? "asce22" : fn?.kds41_17_00 ? "kds" : "table");
const field = (v: number | undefined, fallback: number) => inputNumber(v ?? fallback);

function FunctionForm({ fn, onSaved }: { fn?: SpectrumFunction; onSaved(id: string | null): void }) {
  const [id, setId] = useState(fn?.id ?? "");
  const [kind, setKind] = useState<FunctionKind>(kindOf(fn));
  const [damping, setDamping] = useState(inputNumber(fn?.damping ?? 0.05));
  const [table, setTable] = useState(pointsText(fn?.points ?? STARTER));
  const a = fn?.asce7_16;
  const [ss, setSs] = useState(inputNumber(a?.ss ?? 1));
  const [s1, setS1] = useState(inputNumber(a?.s1 ?? 0.4));
  const [tl, setTl] = useState(inputNumber(a?.tl ?? 8));
  const [site, setSite] = useState<Asce716["site_class"]>(a?.site_class ?? "D");
  const [fa, setFa] = useState(a?.fa === undefined ? "" : inputNumber(a.fa));
  const [fv, setFv] = useState(a?.fv === undefined ? "" : inputNumber(a.fv));
  // ASCE 7-22: the design (SDS, SD1) or MCER (SMS, SM1) spectrum.
  const a22 = fn?.asce7_22;
  const [mce, setMce] = useState(a22 !== undefined && a22.sds === undefined && a22.sms !== undefined);
  const [short22, setShort22] = useState(field(a22?.sds ?? a22?.sms, 1));
  const [one22, setOne22] = useState(field(a22?.sd1 ?? a22?.sm1, 0.6));
  const [tl22, setTl22] = useState(field(a22?.tl, 8));
  const [site22, setSite22] = useState<string>(a22?.site_class ?? "D");
  // KDS: S from the zone or given, or SDS and SD1 given.
  const k = fn?.kds41_17_00;
  const [kdsInput, setKdsInput] = useState<KdsInput>(k?.sds !== undefined ? "values" : k?.s !== undefined ? "s" : "zone");
  const [zone, setZone] = useState<string>(k?.zone ?? "I");
  const [s, setS] = useState(field(k?.s, 0.22));
  const [kSite, setKSite] = useState<string>(k?.site ?? "S4");
  const [deep, setDeep] = useState(k?.deep_stiff_site ?? false);
  const [kSds, setKSds] = useState(field(k?.sds, 0.5));
  const [kSd1, setKSd1] = useState(field(k?.sd1, 0.3));
  const [kTl, setKTl] = useState(field(k?.tl, 5));
  const [error, setError] = useState("");

  /** The function as typed, or a message when a field is not a number. */
  const typed = (): SpectrumFunction | string => {
    const d = parseNumber(damping);
    if (d === null) return t("dlg.enterNumbers");
    if (kind === "table") {
      const points = readPoints(table);
      return points ? { id: id.trim(), damping: d, points } : t("rs.badTable");
    }
    if (kind === "asce22") {
      const [a, b, l] = [short22, one22, tl22].map((x) => parseNumber(x));
      if (a === null || b === null || l === null) return t("dlg.enterNumbers");
      const spec: Asce722Spectrum = mce ? { sms: a, sm1: b, tl: l } : { sds: a, sd1: b, tl: l };
      spec.site_class = site22 as Asce722Spectrum["site_class"];
      return { id: id.trim() || "RS", damping: d, asce7_22: spec };
    }
    if (kind === "kds") {
      const l = parseNumber(kTl);
      if (l === null) return t("dlg.enterNumbers");
      let spec: Kds41Spectrum;
      if (kdsInput === "values") {
        const [a, b] = [kSds, kSd1].map((x) => parseNumber(x));
        if (a === null || b === null) return t("dlg.enterNumbers");
        spec = { sds: a, sd1: b };
      } else {
        spec = { site: kSite as Kds41Spectrum["site"] };
        if (kdsInput === "zone") spec.zone = zone as Kds41Spectrum["zone"];
        else {
          const v = parseNumber(s);
          if (v === null) return t("dlg.enterNumbers");
          spec.s = v;
        }
        if (deep) spec.deep_stiff_site = true;
      }
      spec.tl = l;
      return { id: id.trim() || "RS", damping: d, kds41_17_00: spec };
    }
    const [vs, v1, vl] = [ss, s1, tl].map((x) => parseNumber(x));
    const [vfa, vfv] = [fa, fv].map((x) => (x.trim() === "" ? undefined : parseNumber(x)));
    if (vs === null || v1 === null || vl === null || vfa === null || vfv === null) return t("dlg.enterNumbers");
    const asce: Asce716 = { ss: vs, s1: v1, tl: vl, site_class: site };
    if (vfa !== undefined) asce.fa = vfa;
    if (vfv !== undefined) asce.fv = vfv;
    return { id: id.trim() || "RS", damping: d, asce7_16: asce };
  };

  // The plot: the solver's points (an ASCE 7-16 function's come from the code's tables there).
  const [plot, setPlot] = useState<SpectrumPoints | null>(null);
  const [plotError, setPlotError] = useState("");
  const shown = typed();
  const key = JSON.stringify(shown);
  useEffect(() => {
    if (typeof shown === "string") {
      setPlot(null);
      setPlotError(shown);
      return;
    }
    let live = true;
    const timer = setTimeout(() => {
      backend.spectrum({ ...shown, id: shown.id || "RS" }).then(
        (p) => live && (setPlot(p), setPlotError("")),
        (e) => live && (setPlot(null), setPlotError(e instanceof BackendError ? e.message : String(e))),
      );
    }, 150);
    return () => {
      live = false;
      clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const save = () => {
    const f = typed();
    if (typeof f === "string") return setError(f);
    if (useStore.getState().edit((m) => setSpectrumFunction(m, fn?.id ?? null, { ...f, id: id.trim() }))) {
      setError("");
      onSaved(id.trim());
    }
  };
  const remove = () => {
    if (fn && useStore.getState().edit((m) => deleteSpectrumFunction(m, fn.id))) onSaved(null);
  };

  return (
    <div className="define-form spectrum-form">
      <h4>{fn ? t("rs.function", { id: fn.id }) : t("rs.newFunction")}</h4>
      <label className="row">
        <span>{t("dlg.name")}</span>
        <input aria-label={t("dlg.name")} value={id} onChange={(e) => setId(e.target.value)} style={{ width: 140 }} />
      </label>
      <label className="row">
        <span>{t("rs.kind")}</span>
        <select aria-label={t("rs.kind")} value={kind} onChange={(e) => setKind(e.target.value as FunctionKind)} style={{ width: 160 }}>
          {(Object.keys(KIND_LABELS) as FunctionKind[]).map((k) => (
            <option key={k} value={k}>
              {t(KIND_LABELS[k])}
            </option>
          ))}
        </select>
      </label>
      <NumberField label={t("rs.damping")} value={damping} onChange={setDamping} width={70} />
      {kind === "asce22" ? (
        <div className="field-grid">
          <label className="field">
            <span className="field-label">{t("rs.asce22Type")}</span>
            <select aria-label={t("rs.asce22Type")} value={mce ? "mce" : "design"} onChange={(e) => setMce(e.target.value === "mce")}>
              <option value="design">{t("rs.asce22Design")}</option>
              <option value="mce">{t("rs.asce22Mce")}</option>
            </select>
          </label>
          <NumberField label={t(mce ? "rs.sms" : "rs.sds")} value={short22} onChange={setShort22} unit="g" width={70} />
          <NumberField label={t(mce ? "rs.sm1" : "rs.sd1")} value={one22} onChange={setOne22} unit="g" width={70} />
          <NumberField label={t("rs.tl")} value={tl22} onChange={setTl22} unit="s" width={70} />
          <label className="field">
            <span className="field-label">{t("rs.siteClass")}</span>
            <select aria-label={t("rs.siteClass")} value={site22} onChange={(e) => setSite22(e.target.value)}>
              {ASCE722_SITE_CLASSES.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </label>
        </div>
      ) : kind === "kds" ? (
        <div className="field-grid">
          <label className="field">
            <span className="field-label">{t("rs.kdsInput")}</span>
            <select aria-label={t("rs.kdsInput")} value={kdsInput} onChange={(e) => setKdsInput(e.target.value as KdsInput)}>
              <option value="zone">{t("rs.kdsByZone")}</option>
              <option value="s">{t("rs.kdsByS")}</option>
              <option value="values">{t("rs.kdsByValues")}</option>
            </select>
          </label>
          {kdsInput === "values" ? (
            <>
              <NumberField label={t("rs.sds")} value={kSds} onChange={setKSds} unit="g" width={70} />
              <NumberField label={t("rs.sd1")} value={kSd1} onChange={setKSd1} unit="g" width={70} />
            </>
          ) : (
            <>
              {kdsInput === "zone" ? (
                <label className="field">
                  <span className="field-label">{t("rs.zone")}</span>
                  <select aria-label={t("rs.zone")} value={zone} onChange={(e) => setZone(e.target.value)}>
                    {KDS_ZONES.map((z) => (
                      <option key={z} value={z}>
                        {z}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <NumberField label={t("rs.s")} value={s} onChange={setS} unit="g" width={70} />
              )}
              <label className="field">
                <span className="field-label">{t("rs.siteClass")}</span>
                <select aria-label={t("rs.siteClass")} value={kSite} onChange={(e) => setKSite(e.target.value)}>
                  {KDS_SITES.map((c) => (
                    <option key={c} value={c}>
                      {c}
                    </option>
                  ))}
                </select>
              </label>
              <label className="row">
                <input type="checkbox" aria-label={t("rs.deepStiff")} checked={deep} onChange={(e) => setDeep(e.target.checked)} />
                <span>{t("rs.deepStiff")}</span>
              </label>
            </>
          )}
          <NumberField label={t("rs.tl")} value={kTl} onChange={setKTl} unit="s" width={70} />
        </div>
      ) : kind === "table" ? (
        <label className="field spectrum-table">
          <span className="field-label">{t("rs.points")}</span>
          <textarea aria-label={t("rs.points")} rows={8} cols={24} value={table} onChange={(e) => setTable(e.target.value)} spellCheck={false} />
        </label>
      ) : (
        <div className="field-grid">
          <NumberField label={t("rs.ss")} value={ss} onChange={setSs} unit="g" width={70} />
          <NumberField label={t("rs.s1")} value={s1} onChange={setS1} unit="g" width={70} />
          <NumberField label={t("rs.tl")} value={tl} onChange={setTl} unit="s" width={70} />
          <label className="field">
            <span className="field-label">{t("rs.siteClass")}</span>
            <select aria-label={t("rs.siteClass")} value={site} onChange={(e) => setSite(e.target.value as Asce716["site_class"])}>
              {SITE_CLASSES.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </label>
          <NumberField label={t("rs.fa")} value={fa} onChange={setFa} width={70} />
          <NumberField label={t("rs.fv")} value={fv} onChange={setFv} width={70} />
        </div>
      )}
      <p className="hint">{t(HINTS[kind])}</p>
      {(() => {
        const v = kind === "asce" ? plot?.asce7_16 : kind === "kds" && kdsInput !== "values" ? plot?.kds41_17_00 : undefined;
        return (
          v && (
            <p className="hint note" data-testid="asce-values">
              {t("rs.asceValues", {
                fa: inputNumber(round(v.fa)),
                fv: inputNumber(round(v.fv)),
                sds: inputNumber(round(v.sds)),
                sd1: inputNumber(round(v.sd1)),
              })}
            </p>
          )
        );
      })()}
      {plot ? <SpectrumPlot points={plot.points} /> : <p className="hint note">{plotError}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {fn ? t("dlg.apply") : t("dlg.add")}
        </button>
        {fn && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </div>
  );
}

const round = (v: number) => Number(v.toPrecision(4));

/** Value against period, straight lines between the points and flat beyond them, to 4 s or the last point. */
function SpectrumPlot({ points }: { points: [number, number][] }) {
  const [w, h, pad] = [300, 150, 28];
  const tMax = Math.max(4, points[points.length - 1][0]);
  const vMax = Math.max(...points.map((p) => p[1]), 1e-9) * 1.1;
  const x = (tp: number) => pad + ((w - pad - 8) * tp) / tMax;
  const y = (v: number) => h - pad + 8 - ((h - pad) * v) / vMax;
  const line = [[0, points[0][1]] as [number, number], ...points, [tMax, points[points.length - 1][1]] as [number, number]];
  return (
    <svg className="spectrum-plot" width={w} height={h + 8} role="img" aria-label={t("rs.plot")}>
      <line x1={pad} y1={y(0)} x2={w - 8} y2={y(0)} className="axis" />
      <line x1={pad} y1={y(0)} x2={pad} y2={8} className="axis" />
      <polyline points={line.map(([tp, v]) => `${x(tp)},${y(v)}`).join(" ")} className="curve" fill="none" />
      <text x={w - 8} y={h + 4} textAnchor="end">
        {t("rs.plotAxis", { t: inputNumber(round(tMax)) })}
      </text>
      <text x={pad + 4} y={16}>
        {inputNumber(round(vMax / 1.1))}
      </text>
    </svg>
  );
}

// ---- Response spectrum cases (Define > Load Cases) ----

interface LoadRow {
  dir: SpectrumLoad["dir"];
  fn: string;
  scale: string;
  angle: string;
}

export function SpectrumCaseForm({ spectrumCase, onSaved, typeSelect }: { spectrumCase?: SpectrumCase; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const functions = model.spectrum_functions ?? [];
  const firstFn = functions[0]?.id ?? "";
  const c = spectrumCase;
  const [id, setId] = useState(c?.id ?? "");
  const [rows, setRows] = useState<LoadRow[]>(
    c
      ? c.loads.map((l) => ({ dir: l.dir, fn: l.function, scale: U.show(l.scale, "acceleration"), angle: inputNumber(l.angle ?? 0) }))
      : [{ dir: "X", fn: firstFn, scale: U.show(G, "acceleration"), angle: "0" }],
  );
  const [damping, setDamping] = useState(inputNumber(c?.damping ?? 0.05));
  const [modalRule, setModalRule] = useState<SpectrumCase["modal_combination"]>(c?.modal_combination ?? "cqc");
  const [dirRule, setDirRule] = useState<SpectrumCase["directional_combination"]>(c?.directional_combination ?? "srss");
  const [absFactor, setAbsFactor] = useState(inputNumber(c?.abs_factor ?? 1));
  const [ecc, setEcc] = useState(inputNumber(c?.eccentricity ?? 0));
  // The modal case it uses: "" the first one.
  const [modalCase, setModalCase] = useState(c?.modal ?? "");
  const [error, setError] = useState("");
  const setRow = (i: number, patch: Partial<LoadRow>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));

  const save = () => {
    const loads: SpectrumLoad[] = [];
    for (const r of rows) {
      const scale = U.read(r.scale, "acceleration");
      const angle = parseNumber(r.angle, true);
      if (scale === null || angle === null) return setError(t("err.spectrumScale"));
      loads.push({ dir: r.dir, function: r.fn, scale, ...(angle ? { angle } : {}) });
    }
    const [d, af, e] = [parseNumber(damping), parseNumber(absFactor), parseNumber(ecc, true)];
    if (d === null || af === null || e === null) return setError(t("dlg.enterNumbers"));
    const next: SpectrumCase = { id: id.trim(), loads, damping: d, modal_combination: modalRule, directional_combination: dirRule, abs_factor: af, eccentricity: e, ...(modalCase ? { modal: modalCase } : {}) };
    if (useStore.getState().edit((m) => setSpectrumCase(m, c?.id ?? null, next))) {
      setError("");
      onSaved(next.id);
    }
  };
  const remove = () => {
    if (c && useStore.getState().edit((m) => deleteSpectrumCase(m, c.id))) onSaved(null);
  };

  return (
    <div className="define-form combo-form">
      <h4>{c ? t("rs.case", { id: c.id }) : t("df.newLoadCase")}</h4>
      {typeSelect}
      <label className="row">
        <span>{t("dlg.name")}</span>
        <input aria-label={t("dlg.name")} value={id} onChange={(e) => setId(e.target.value)} style={{ width: 140 }} />
      </label>
      {functions.length === 0 && <p className="error">{t("rs.noFunctions")}</p>}
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("rs.dir")}</th>
            <th>{t("rs.functionCol")}</th>
            <th>{t("rs.scale", { unit: U.label("acceleration") })}</th>
            <th>{t("rs.angle")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                <select aria-label={`${t("rs.dir")} ${i + 1}`} value={r.dir} onChange={(e) => setRow(i, { dir: e.target.value as LoadRow["dir"] })}>
                  {SPECTRUM_DIRS.map((d) => (
                    <option key={d} value={d}>
                      {d}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <select aria-label={`${t("rs.functionCol")} ${i + 1}`} value={r.fn} onChange={(e) => setRow(i, { fn: e.target.value })}>
                  {functions.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.id}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <input aria-label={`${t("rs.scaleShort")} ${i + 1}`} value={r.scale} onChange={(e) => setRow(i, { scale: e.target.value })} style={{ width: 80 }} />
              </td>
              <td>
                <input aria-label={`${t("rs.angle")} ${i + 1}`} value={r.angle} onChange={(e) => setRow(i, { angle: e.target.value })} style={{ width: 50 }} disabled={r.dir === "Z"} />
              </td>
              <td>
                <button aria-label={t("df.comboRemoveRow", { n: i + 1 })} onClick={() => setRows(rows.filter((_, k) => k !== i))}>
                  ✕
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="buttons">
        <button onClick={() => setRows([...rows, { dir: "Y", fn: firstFn, scale: U.show(G, "acceleration"), angle: "0" }])} disabled={!firstFn}>
          {t("df.comboAddRow")}
        </button>
      </div>
      <div className="field-grid">
        <NumberField label={t("rs.damping")} value={damping} onChange={setDamping} width={70} />
        <label className="field">
          <span className="field-label">{t("rs.modalRule")}</span>
          <select aria-label={t("rs.modalRule")} value={modalRule} onChange={(e) => setModalRule(e.target.value as SpectrumCase["modal_combination"])}>
            {MODAL_COMBINATIONS.map((k) => (
              <option key={k} value={k}>
                {t(`rs.rule.${k}` as Key)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span className="field-label">{t("rs.dirRule")}</span>
          <select aria-label={t("rs.dirRule")} value={dirRule} onChange={(e) => setDirRule(e.target.value as SpectrumCase["directional_combination"])}>
            {DIRECTIONAL_COMBINATIONS.map((k) => (
              <option key={k} value={k}>
                {t(`rs.rule.${k}` as Key)}
              </option>
            ))}
          </select>
        </label>
        {dirRule === "absolute" && <NumberField label={t("rs.absFactor")} value={absFactor} onChange={setAbsFactor} width={70} />}
        <NumberField label={t("rs.eccentricity")} value={ecc} onChange={setEcc} width={70} />
        {(modalIds(model).length > 1 || modalCase) && (
          <label className="row">
            <span>{t("rs.modal")}</span>
            <select aria-label={t("rs.modal")} value={modalCase} onChange={(e) => setModalCase(e.target.value)}>
              <option value="">{t("rs.modalFirst", { id: firstModal(model)?.id ?? "" })}</option>
              {[...new Set([...modalIds(model).slice(1), ...(modalCase ? [modalCase] : [])])].map((x) => (
                <option key={x} value={x}>
                  {x}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      <p className="hint">{t("rs.caseHint", { g: U.show(G, "acceleration"), unit: U.label("acceleration") })}</p>
      {!firstModal(model) && <p className="hint note">{t("rs.modalOn", { n: DEFAULT_MODES })}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {c ? t("dlg.apply") : t("dlg.add")}
        </button>
        {c && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </div>
  );
}
