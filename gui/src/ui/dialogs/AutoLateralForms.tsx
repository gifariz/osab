// Define > Load Patterns, a Wind or Seismic pattern's automatic lateral loads: none, user story loads, or a code's
// loads (seismic: the equivalent lateral force of ASCE 7-16, ASCE 7-22 or KDS 41 17 00; wind: ASCE 7-16, ASCE 7-22 or
// KDS 41 12 00). The windows' contents and their reading back are in model/lateralForms.ts.

import { useState, type ReactNode } from "react";

import { t, type Key } from "../../i18n";
import { editErrorText, errorText } from "../../i18n/editError";
import { backend } from "../../ipc/backend";
import { sdsOfPoints, seismicSpec, seismicState, windShows, windSpec, windState, WIDTH_KEYS, type SeismicKind, type SeismicNum, type SeismicState, type ExposureFrom, type WindKind, type WindNum, type WindState } from "../../model/lateralForms";
import { runCommand } from "../../commands/registry";
import { EditError, withStories } from "../../model/ops";
import { KDS_SITES, type Asce716Seismic, type LoadPattern, type SeismicSpectrum } from "../../model/types";
import { inputNumber } from "../../units/numbers";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { NumberField } from "../Dialog";

export type AutoKind = "none" | "user" | "asce7-16" | "asce7-22" | "kds41-17-00" | "kds41-12-00";

/** The kind of automatic loads a pattern has now. */
export const autoKindOf = (p: LoadPattern): AutoKind => (!p.auto ? "none" : p.auto === "user-wind" || p.auto === "user-seismic" ? "user" : p.auto);

/** The codes a pattern's type offers, with their names. */
const SEISMIC_CODES: [SeismicKind, Key][] = [
  ["asce7-16", "al.kind.asce"],
  ["asce7-22", "al.kind.asce22"],
  ["kds41-17-00", "al.kind.kds"],
];
const WIND_CODES: [WindKind, Key][] = [
  ["asce7-16", "al.kind.asce"],
  ["asce7-22", "al.kind.asce22"],
  ["kds41-12-00", "al.kind.kdsWind"],
];

/** The choice of automatic lateral loads; `user` is the form of user story loads. */
export function AutoLateralForm({ pattern, user }: { pattern: LoadPattern; user: ReactNode }) {
  const now = autoKindOf(pattern);
  const [kind, setKind] = useState<AutoKind>(now);
  const seismic = pattern.type === "seismic";
  const codes = seismic ? SEISMIC_CODES : WIND_CODES;
  const isCode = codes.some(([k]) => k === kind);
  return (
    <div className="auto-lateral">
      <label className="row">
        <span>{t("al.kind")}</span>
        <select aria-label={t("al.kind")} value={kind} onChange={(e) => setKind(e.target.value as AutoKind)} style={{ width: 220 }}>
          <option value="none">{t("al.kind.none")}</option>
          <option value="user">{t(seismic ? "al.kind.userSeismic" : "al.kind.userWind")}</option>
          {codes.map(([k, key]) => (
            <option key={k} value={k}>
              {t(key)}
            </option>
          ))}
        </select>
      </label>
      {kind === "none" && <NoneForm pattern={pattern} />}
      {kind === "user" && user}
      {/* A form starts from the pattern's settings only when they are of that code (a code's units and defaults differ). */}
      {isCode && seismic && <SeismicForm key={`${pattern.id}|${kind}`} pattern={pattern} kind={kind as SeismicKind} own={now === kind} />}
      {isCode && !seismic && <WindForm key={`${pattern.id}|${kind}`} pattern={pattern} kind={kind as WindKind} own={now === kind} />}
    </div>
  );
}

function NoneForm({ pattern }: { pattern: LoadPattern }) {
  if (!pattern.auto) return <p className="hint">{t("al.noneHint")}</p>;
  return (
    <div className="buttons">
      <button onClick={() => runCommand("loadPattern.codeLoads", { pattern: pattern.id, kind: "asce7-16", spec: null })}>{t("al.remove")}</button>
    </div>
  );
}

/** The model's story names, lowest first (the base included). */
function useStoryNames() {
  const model = useStore((s) => s.model);
  return (withStories(model).stories ?? []).map((s) => s.id);
}

function StorySelect({ label, value, onChange, stories }: { label: string; value: string; onChange(v: string): void; stories: string[] }) {
  return (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} style={{ width: 160 }}>
        <option value="">{t("al.storyDefault")}</option>
        {stories.map((s) => (
          <option key={s} value={s}>
            {s}
          </option>
        ))}
      </select>
    </label>
  );
}

function Choice<V extends string>({ label, value, onChange, options, width = 160, disabled }: { label: string; value: V; onChange(v: V): void; options: [V, string][]; width?: number; disabled?: boolean }) {
  return (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value as V)} style={{ width }} disabled={disabled}>
        {options.map(([v, text]) => (
          <option key={v} value={v}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );
}

function Check({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange(v: boolean): void; disabled?: boolean }) {
  return (
    <label className="row">
      <input type="checkbox" aria-label={label} checked={checked} onChange={(e) => onChange(e.target.checked)} disabled={disabled} />
      <span>{label}</span>
    </label>
  );
}

function RemoveRow({ n, onClick, disabled }: { n: number; onClick(): void; disabled?: boolean }) {
  return (
    <button aria-label={t("df.comboRemoveRow", { n })} onClick={onClick} disabled={disabled}>
      ✕
    </button>
  );
}

const NONE: never[] = [];

const ECC: { v: "" | "1" | "-1"; key: Key }[] = [
  { v: "", key: "al.ecc.none" },
  { v: "1", key: "al.ecc.plus" },
  { v: "-1", key: "al.ecc.minus" },
];

const SEISMIC_TITLES: Record<SeismicKind, Key> = { "asce7-16": "al.seismicTitle", "asce7-22": "al.seismicTitle22", "kds41-17-00": "al.seismicTitleKds" };

/** A code's seismic loads of a Seismic pattern. */
function SeismicForm({ pattern, kind, own }: { pattern: LoadPattern; kind: SeismicKind; own: boolean }) {
  const u = useUnits();
  const stories = useStoryNames();
  // A selector returns the stored list itself (a new empty list each call would never settle).
  const functions = useStore((s) => s.model.spectrum_functions) ?? NONE;
  const dias = (useStore((s) => s.model.diaphragms) ?? NONE).map((d) => d.id);
  const from = own ? (kind === "asce7-16" ? pattern.seismic : pattern.seismic_spectrum) : undefined;
  const [st, setSt] = useState<SeismicState>(() => seismicState(kind, from, u));
  const [fn, setFn] = useState(functions[0]?.id ?? "");
  const [error, setError] = useState("");
  const set = (patch: Partial<SeismicState>) => setSt((x) => ({ ...x, ...patch }));
  const field = (k: SeismicNum, label: string, unit?: string) => (
    <NumberField key={k} label={label} value={st.num[k]} onChange={(v) => setSt((x) => ({ ...x, num: { ...x.num, [k]: v } }))} width={70} unit={unit} />
  );
  const dirs = st.dirs;
  const save = () => {
    const r = seismicSpec(kind, st, u);
    if ("error" in r) return setError(editErrorText(new EditError(r.error)));
    if (runCommand("loadPattern.codeLoads", { pattern: pattern.id, kind, spec: r.spec as Asce716Seismic | SeismicSpectrum })) setError("");
  };
  const takePoints = async () => {
    const f = functions.find((x) => x.id === fn);
    if (!f) return;
    try {
      const pts = (await backend.spectrum(f)).points;
      const sds = sdsOfPoints(pts);
      setSt((x) => ({ ...x, points: pts.map(([a, b]) => ({ t: inputNumber(a), sa: inputNumber(b) })), num: { ...x.num, ...(sds > 0 ? { sds: inputNumber(sds) } : {}) } }));
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <div className="asce-form">
      <h4>{t(SEISMIC_TITLES[kind])}</h4>
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("al.dir")}</th>
            <th>{t("al.ecc")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {dirs.map((d, i) => (
            <tr key={i}>
              <td>
                <select aria-label={`${t("al.dir")} ${i + 1}`} value={d.dir} onChange={(e) => set({ dirs: dirs.map((x, k) => (k === i ? { ...x, dir: e.target.value as "X" | "Y" } : x)) })}>
                  <option value="X">X</option>
                  <option value="Y">Y</option>
                </select>
              </td>
              <td>
                <select
                  aria-label={`${t("al.ecc")} ${i + 1}`}
                  value={d.eccentricity ? String(d.eccentricity) : ""}
                  onChange={(e) => set({ dirs: dirs.map((x, k) => (k === i ? { dir: x.dir, ...(e.target.value ? { eccentricity: Number(e.target.value) as 1 | -1 } : {}) } : x)) })}
                >
                  {ECC.map((c) => (
                    <option key={c.v} value={c.v}>
                      {t(c.key)}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <RemoveRow n={i + 1} onClick={() => set({ dirs: dirs.filter((_, k) => k !== i) })} disabled={dirs.length === 1} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="buttons">
        <button onClick={() => set({ dirs: [...dirs, { dir: "X" }] })}>{t("al.addDir")}</button>
      </div>
      <p className="hint">{t("al.dirsHint")}</p>
      {field("ecc_ratio", t("al.eccRatio"))}
      <h5>{t("al.overrides")}</h5>
      <p className="hint">{t("al.overridesHint")}</p>
      {st.overrides.length > 0 && (
        <table className="data combo-rows">
          <thead>
            <tr>
              <th>{t("lp.story")}</th>
              <th>{t("lp.diaphragm")}</th>
              <th>
                {t("al.distance")} ({u.label("distance")})
              </th>
              <th />
            </tr>
          </thead>
          <tbody>
            {st.overrides.map((r, i) => {
              const setRow = (patch: Partial<SeismicState["overrides"][number]>) => set({ overrides: st.overrides.map((x, k) => (k === i ? { ...x, ...patch } : x)) });
              return (
                <tr key={i}>
                  <td>
                    <select aria-label={`${t("al.overrides")}: ${t("lp.story")} ${i + 1}`} value={r.story} onChange={(e) => setRow({ story: e.target.value })}>
                      {[...new Set([...stories.slice(1), r.story])].map((x) => (
                        <option key={x} value={x}>
                          {x}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>
                    <select aria-label={`${t("al.overrides")}: ${t("lp.diaphragm")} ${i + 1}`} value={r.diaphragm} onChange={(e) => setRow({ diaphragm: e.target.value })}>
                      {[...new Set([...dias, r.diaphragm])].map((x) => (
                        <option key={x} value={x}>
                          {x}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>
                    <input aria-label={`${t("al.distance")} ${i + 1}`} value={r.distance} onChange={(e) => setRow({ distance: e.target.value })} style={{ width: 64 }} />
                  </td>
                  <td>
                    <RemoveRow n={i + 1} onClick={() => set({ overrides: st.overrides.filter((_, k) => k !== i) })} />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      <div className="buttons">
        <button onClick={() => set({ overrides: [...st.overrides, { story: stories[stories.length - 1] ?? "", diaphragm: dias[0] ?? "", distance: "0" }] })} disabled={stories.length < 2 || !dias.length}>
          {t("al.addOverride")}
        </button>
      </div>
      <Choice
        label={t("al.period")}
        value={st.period}
        onChange={(period) => set({ period })}
        width={220}
        options={[
          ["approximate", t("al.period.approximate")],
          ["program", t("al.period.program")],
          ["user", t("al.period.user")],
        ]}
      />
      {st.period === "user" && field("t", t("al.t"), "s")}
      {st.period !== "user" && (
        <>
          {field("ct", t("al.ct"))}
          {field("x", t("al.x"))}
          <p className="hint">{t(kind === "kds41-17-00" ? "al.ctHint.metres" : "al.ctHint.feet")}</p>
        </>
      )}
      {kind === "asce7-16" && (
        <>
          {field("ss", t("al.ss"), "g")}
          {field("s1", t("al.s1"), "g")}
          {field("tl", t("al.tl"), "s")}
          <Choice label={t("al.site")} value={st.site} onChange={(site) => set({ site })} options={[...["A", "B", "C", "D", "E"].map((c) => [c, c] as [string, string]), ["", t("al.siteUser")]]} />
          {!st.site && (
            <>
              {field("fa", "Fa")}
              {field("fv", "Fv")}
            </>
          )}
        </>
      )}
      {kind === "asce7-22" && (
        <>
          <Choice
            label={t("al.method")}
            value={String(st.method) as "1" | "2"}
            onChange={(m) => set({ method: Number(m) as 1 | 2 })}
            width={220}
            options={[
              ["2", t("al.method.2")],
              ["1", t("al.method.1")],
            ]}
          />
          {field("sds", t("al.sds"), "g")}
          {st.method === 2 ? (
            <>
              {field("sd1", t("al.sd1"), "g")}
              {field("tl", t("al.tl"), "s")}
            </>
          ) : (
            field("sd1", t("al.sd1Cu"), "g")
          )}
          {field("s1", t("al.s1Min"), "g")}
          <p className="hint">{t("al.s1Hint")}</p>
          {st.method === 1 && (
            <>
              <h5>{t("al.points")}</h5>
              <p className="hint">{t("al.method1Hint")}</p>
              <div className="row">
                <Choice label={t("al.fromFunction")} value={fn} onChange={setFn} options={functions.map((f) => [f.id, f.id] as [string, string])} disabled={!functions.length} />
                <button onClick={takePoints} disabled={!fn}>
                  {t("al.takePoints")}
                </button>
              </div>
              <p className="hint">{t("al.fromFunctionHint")}</p>
              {st.points.length > 0 && (
                <table className="data combo-rows">
                  <thead>
                    <tr>
                      <th>{t("al.pointT")}</th>
                      <th>{t("al.pointSa")}</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody>
                    {st.points.map((p, i) => (
                      <tr key={i}>
                        <td>
                          <input aria-label={`${t("al.pointT")} ${i + 1}`} value={p.t} onChange={(e) => set({ points: st.points.map((q, k) => (k === i ? { ...q, t: e.target.value } : q)) })} style={{ width: 64 }} />
                        </td>
                        <td>
                          <input aria-label={`${t("al.pointSa")} ${i + 1}`} value={p.sa} onChange={(e) => set({ points: st.points.map((q, k) => (k === i ? { ...q, sa: e.target.value } : q)) })} style={{ width: 64 }} />
                        </td>
                        <td>
                          <RemoveRow n={i + 1} onClick={() => set({ points: st.points.filter((_, k) => k !== i) })} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <div className="buttons">
                <button onClick={() => set({ points: [...st.points, { t: "", sa: "" }] })}>{t("al.addPoint")}</button>
              </div>
            </>
          )}
        </>
      )}
      {kind === "kds41-17-00" && (
        <>
          <Choice
            label={t("al.method")}
            value={st.kdsFrom}
            onChange={(kdsFrom) => set({ kdsFrom })}
            width={220}
            options={[
              ["zone", t("al.kdsFrom.zone")],
              ["values", t("al.kdsFrom.values")],
            ]}
          />
          {st.kdsFrom === "zone" ? (
            <>
              <Choice
                label={t("al.zone")}
                value={st.zone}
                onChange={(zone) => set({ zone })}
                options={[
                  ["I", t("al.zone.I")],
                  ["II", t("al.zone.II")],
                  ["User", t("al.zone.User")],
                ]}
              />
              {st.zone === "User" && field("s", t("al.s"), "g")}
              <Choice label={t("al.site")} value={st.site} onChange={(site) => set({ site })} width={80} options={KDS_SITES.map((c) => [c, c] as [string, string])} />
              <Check label={t("al.deep")} checked={st.deep} onChange={(deep) => set({ deep })} />
              <p className="hint">{t("al.deepHint")}</p>
            </>
          ) : (
            <>
              {field("sds", t("al.sds"), "g")}
              {field("sd1", t("al.sd1"), "g")}
            </>
          )}
          {field("tl", t("al.tl"), "s")}
        </>
      )}
      {field("r", "R")}
      {field("omega", "Ω0")}
      {field("cd", "Cd")}
      {field("ie", "Ie")}
      <StorySelect label={t("al.top")} value={st.top} onChange={(top) => set({ top })} stories={stories} />
      <StorySelect label={t("al.bottom")} value={st.bottom} onChange={(bottom) => set({ bottom })} stories={stories} />
      <div className="buttons">
        <button className="primary" onClick={save}>
          {t("al.apply")}
        </button>
      </div>
      {error && <p className="error">{error}</p>}
    </div>
  );
}

const WIND_TITLES: Record<WindKind, Key> = { "asce7-16": "al.windTitle", "asce7-22": "al.windTitle22", "kds41-12-00": "al.windTitleKds" };

/** A code's wind loads of a Wind pattern. */
function WindForm({ pattern, kind, own }: { pattern: LoadPattern; kind: WindKind; own: boolean }) {
  const u = useUnits();
  const model = useStore((s) => s.model);
  const stories = useStoryNames();
  const dias = (model.diaphragms ?? []).map((d) => d.id);
  const [st, setSt] = useState<WindState>(() => windState(kind, own ? pattern.wind : undefined, u));
  const [error, setError] = useState("");
  const set = (patch: Partial<WindState>) => setSt((x) => ({ ...x, ...patch }));
  const field = (k: WindNum, label: string, unit?: string, disabled?: boolean) => (
    <NumberField key={k} label={label} value={st.num[k]} onChange={(v) => setSt((x) => ({ ...x, num: { ...x.num, [k]: v } }))} width={70} unit={unit} disabled={disabled} />
  );
  const sh = windShows(kind, st);
  const save = () => {
    const r = windSpec(kind, st, u);
    if ("error" in r) return setError(t(r.error));
    if (runCommand("loadPattern.codeLoads", { pattern: pattern.id, kind, spec: r.spec })) setError("");
  };
  const widths = st.widths;
  const setWidth = (i: number, patch: Partial<WindState["widths"][number]>) => set({ widths: widths.map((r, k) => (k === i ? { ...r, ...patch } : r)) });
  return (
    <div className="asce-form">
      <h4>{t(WIND_TITLES[kind])}</h4>
      <Choice
        label={t("al.exposureFrom")}
        value={st.exposureFrom}
        onChange={(exposureFrom) => set({ exposureFrom })}
        width={240}
        options={[
          ["diaphragms", t("al.exposureFrom.diaphragms")],
          ["areas", t("al.exposureFrom.areas")],
          ...(sh.kds
            ? ([
                ["frames", t("al.exposureFrom.frames")],
                ["areas-and-frames", t("al.exposureFrom.areasFrames")],
              ] as [ExposureFrom, string][])
            : []),
        ]}
      />
      {sh.kds && (
        <Choice
          label={t("al.procedure")}
          value={sh.simplified ? "simplified" : "general"}
          onChange={(v) => set({ simplified: v === "simplified" })}
          width={220}
          disabled={!sh.diaphragms}
          options={[
            ["general", t("al.procedure.general")],
            ["simplified", t("al.procedure.simplified")],
          ]}
        />
      )}
      {(sh.diaphragms || sh.frames) && field("angle", t("al.angle"), "°")}
      {sh.cases && (
        <>
          <Check label={t("al.allCases")} checked={st.all} onChange={(all) => set({ all })} />
          <Choice label={t("al.case")} value={st.caseNo} onChange={(caseNo) => set({ caseNo })} width={80} disabled={st.all} options={["1", "2", "3", "4"].map((c) => [c, c] as [string, string])} />
          {field("e1", "e1")}
          {field("e2", "e2")}
        </>
      )}
      {field("speed", t(sh.kds ? "al.speedV0" : "al.speed"), sh.kds ? "m/s" : "mph")}
      <Choice label={t(sh.kds ? "al.terrain" : "al.exposure")} value={st.exposure} onChange={(exposure) => set({ exposure })} width={80} options={(sh.kds ? ["A", "B", "C", "D"] : ["B", "C", "D"]).map((c) => [c, c] as [string, string])} />
      {field("kzt", "Kzt")}
      {sh.kds ? (
        <>
          {field("kd", "KD")}
          {field("importance", t("al.importance"))}
        </>
      ) : (
        <>
          {field("ke", "Ke")}
          {field("gust", t("al.gust"))}
          {field("kd", "Kd")}
        </>
      )}
      {sh.simplified && field("ce", t("al.ce"))}
      {sh.kds && sh.general && (
        <>
          <Check label={t("al.flexible")} checked={st.flexible} onChange={(flexible) => set({ flexible })} />
          {(sh.flexible || sh.response) && field("damping", t("al.damping"))}
          {sh.diaphragms && (
            <>
              <Check label={t("al.highRise")} checked={st.highRise} onChange={(highRise) => set({ highRise })} />
              <Check label={t("al.across")} checked={st.across} onChange={(across) => set({ across })} />
              <Check label={t("al.torsion")} checked={st.torsion && st.highRise} onChange={(torsion) => set({ torsion })} disabled={!st.highRise} />
              <p className="hint">{t("al.highRiseHint")}</p>
              {sh.highRise && (sh.across || sh.response) && field("damping_across", t("al.dampingAcross"))}
              {(sh.torsion || (sh.highRise && sh.response)) && field("damping_torsion", t("al.dampingTorsion"))}
              {sh.highRise && (
                <>
                  {field("scale_along", t("al.scaleAlong"))}
                  {field("scale_across", t("al.scaleAcross"))}
                  {field("scale_torsion", t("al.scaleTorsion"))}
                </>
              )}
              <Check label={t("al.response")} checked={st.response} onChange={(response) => set({ response })} />
              <p className="hint">{t("al.responseHint")}</p>
              {sh.response && (
                <>
                  {field("damping_accel", t("al.dampingAccel"))}
                  {field("damping_accel_across", t("al.dampingAccelAcross"))}
                  {field("damping_accel_torsion", t("al.dampingAccelTorsion"))}
                </>
              )}
            </>
          )}
        </>
      )}
      {sh.kds && (
        <>
          <h5>{t("al.userValues")}</h5>
          <p className="hint">{t("al.userValuesHint")}</p>
          {sh.general && (
            <>
              {field("gd", t("al.gd"))}
              {field("beta", t("al.beta"))}
              {field("frequency_x", t("al.frequencyX"), "Hz")}
              {field("frequency_y", t("al.frequencyY"), "Hz")}
            </>
          )}
          {(["height", "width", "depth"] as const).map((k) => (
            <NumberField key={k} label={t(`al.${k}` as Key)} value={st.len[k]} onChange={(v) => set({ len: { ...st.len, [k]: v } })} width={70} unit={u.label("distance")} />
          ))}
        </>
      )}
      <StorySelect label={t("al.top")} value={st.top} onChange={(top) => set({ top })} stories={stories} />
      <StorySelect label={t("al.bottom")} value={st.bottom} onChange={(bottom) => set({ bottom })} stories={stories} />
      {sh.diaphragms && (
        <>
          <NumberField label={t("al.parapet")} value={st.len.parapet} onChange={(v) => set({ len: { ...st.len, parapet: v } })} width={70} unit={u.label("distance")} />
          {!sh.kds && <Check label={t("al.cpUser")} checked={st.cpUser} onChange={(cpUser) => set({ cpUser })} />}
          {!sh.kds && st.cpUser && (
            <>
              {field("cp_windward", t("al.cpWindward"))}
              {field("cp_leeward", t("al.cpLeeward"))}
            </>
          )}
          {sh.cpSecond && (
            <>
              <Check label={t("al.cpSecond")} checked={st.cpSecond} onChange={(cpSecond) => set({ cpSecond })} />
              <p className="hint">{t("al.cpSecondHint")}</p>
              {st.cpSecond && (
                <>
                  {field("cp_windward_second", t("al.cpWindward2"))}
                  {field("cp_leeward_second", t("al.cpLeeward2"))}
                </>
              )}
            </>
          )}
          <h5>{t("al.widths")}</h5>
          <p className="hint">{t("al.widthsHint")}</p>
          {widths.length > 0 && (
            <table className="data combo-rows">
              <thead>
                <tr>
                  <th>{t("lp.story")}</th>
                  <th>{t("lp.diaphragm")}</th>
                  {WIDTH_KEYS.map((k) => (
                    <th key={k}>
                      {t(`al.w.${k}` as Key)} ({u.label("distance")})
                    </th>
                  ))}
                  <th />
                </tr>
              </thead>
              <tbody>
                {widths.map((r, i) => (
                  <tr key={i}>
                    <td>
                      <select aria-label={`${t("lp.story")} ${i + 1}`} value={r.story} onChange={(e) => setWidth(i, { story: e.target.value })}>
                        {[...new Set([...stories.slice(1), r.story])].map((s) => (
                          <option key={s} value={s}>
                            {s}
                          </option>
                        ))}
                      </select>
                    </td>
                    <td>
                      <select aria-label={`${t("lp.diaphragm")} ${i + 1}`} value={r.diaphragm} onChange={(e) => setWidth(i, { diaphragm: e.target.value })}>
                        {[...new Set([...dias, r.diaphragm])].map((s) => (
                          <option key={s} value={s}>
                            {s}
                          </option>
                        ))}
                      </select>
                    </td>
                    {WIDTH_KEYS.map((k) => (
                      <td key={k}>
                        <input aria-label={`${t(`al.w.${k}` as Key)} ${i + 1}`} value={r[k]} onChange={(e) => setWidth(i, { [k]: e.target.value })} style={{ width: 64 }} />
                      </td>
                    ))}
                    <td>
                      <RemoveRow n={i + 1} onClick={() => set({ widths: widths.filter((_, k) => k !== i) })} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <div className="buttons">
            <button
              onClick={() => set({ widths: [...widths, { story: stories[stories.length - 1] ?? "", diaphragm: dias[0] ?? "", width: "0", depth: "0", x: "0", y: "0" }] })}
              disabled={stories.length < 2 || !dias.length}
            >
              {t("al.addWidth")}
            </button>
          </div>
        </>
      )}
      {sh.areas && <AreaCpTable st={st} set={set} hint={t(sh.kds ? "al.areaCpHintKds" : "al.areaCpHint")} />}
      {sh.frames && (
        <>
          {field("solidity", t("al.solidity"))}
          <p className="hint">{t("al.solidityHint")}</p>
        </>
      )}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {t("al.apply")}
        </button>
      </div>
      {error && <p className="error">{error}</p>}
    </div>
  );
}

/** The areas that take wind, with their pressure coefficients and faces. */
function AreaCpTable({ st, set, hint }: { st: WindState; set(patch: Partial<WindState>): void; hint: string }) {
  const areas = useStore((s) => s.model.areas) ?? NONE;
  const selected = useStore((s) => s.selection.areas);
  const ids = areas.filter((a) => !a.opening).map((a) => a.id);
  const rows = st.areaCp;
  const setRow = (i: number, patch: Partial<WindState["areaCp"][number]>) => set({ areaCp: rows.map((r, k) => (k === i ? { ...r, ...patch } : r)) });
  const known = new Set(ids);
  const addSelected = () => {
    const have = new Set(rows.map((r) => r.area));
    set({ areaCp: [...rows, ...selected.filter((a) => known.has(a) && !have.has(a)).map((area) => ({ area, cp: "0.8", face: "windward" as const }))] });
  };
  return (
    <>
      <h5>{t("al.areaCp")}</h5>
      <p className="hint">{hint}</p>
      <datalist id="al-area-names">
        {ids.map((a) => (
          <option key={a} value={a} />
        ))}
      </datalist>
      {rows.length > 0 && (
        <table className="data combo-rows">
          <thead>
            <tr>
              <th>{t("al.area")}</th>
              <th>{t("al.cp")}</th>
              <th>{t("al.face")}</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i}>
                <td>
                  <input aria-label={`${t("al.area")} ${i + 1}`} list="al-area-names" value={r.area} onChange={(e) => setRow(i, { area: e.target.value })} style={{ width: 90 }} />
                </td>
                <td>
                  <input aria-label={`${t("al.cp")} ${i + 1}`} value={r.cp} onChange={(e) => setRow(i, { cp: e.target.value })} style={{ width: 64 }} />
                </td>
                <td>
                  <select aria-label={`${t("al.face")} ${i + 1}`} value={r.face} onChange={(e) => setRow(i, { face: e.target.value as "windward" | "leeward" })}>
                    <option value="windward">{t("al.face.windward")}</option>
                    <option value="leeward">{t("al.face.leeward")}</option>
                  </select>
                </td>
                <td>
                  <RemoveRow n={i + 1} onClick={() => set({ areaCp: rows.filter((_, k) => k !== i) })} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="buttons">
        <button onClick={() => set({ areaCp: [...rows, { area: ids[0] ?? "", cp: "0.8", face: "windward" }] })} disabled={!ids.length}>
          {t("al.addArea")}
        </button>
        <button onClick={addSelected} disabled={!selected.some((a) => known.has(a))}>
          {t("al.addSelectedAreas")}
        </button>
      </div>
    </>
  );
}
