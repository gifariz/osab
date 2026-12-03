// Analyze > Cracking Settings: the bars of cracked floors, whether beams crack and how cracked load cases converge;
// Assign > Shell > Floor Cracking and Assign > Frame > Beam Cracking: which floors and beams cracked load cases consider.

import { useState } from "react";

import { getLang, t, tn } from "../../i18n";
import { errorText } from "../../i18n/editError";
import { deleteCaseResults, runAnalysis } from "../../actions";
import { backend } from "../../ipc/backend";
import { canCrack } from "../../model/crackable";
import { EditError, convergeBy, setAreaCracking, setCracking, setFrameCracking, type ConvergeBy } from "../../model/ops";
import { REBAR_E_DEFAULT, type Cracking, type CrackingBars } from "../../model/types";
import type { UnitFormat } from "../../units/display";
import { inputNumber } from "../../units/numbers";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog, NumberField, parseNumber } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

/**
 * New settings, in kN and m like every model in the app: 0.75 in covers and a 0.75 in bar when the display units
 * are US, else 20 mm covers and a 16 mm bar.
 */
export function newCracking(us: boolean): Cracking {
  const [cover, bar] = us ? [0.75 * 0.0254, 0.75 * 0.0254] : [0.02, 0.016];
  return { cover_top: cover, cover_bottom: cover, bar_diameter: bar };
}

interface BarTexts {
  on: boolean;
  area: string;
  spacing: string;
}

export function CrackingDialog() {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const start = model.cracking ?? newCracking(U.system === "US");
  const [ratio, setRatio] = useState(inputNumber(start.min_tension_ratio ?? 0.0018));
  const [coverTop, setCoverTop] = useState(U.show(start.cover_top, "sectionLength"));
  const [coverBottom, setCoverBottom] = useState(U.show(start.cover_bottom, "sectionLength"));
  const [diameter, setDiameter] = useState(U.show(start.bar_diameter, "sectionLength"));
  const [inner, setInner] = useState<"1" | "2">(start.inner ?? "2");
  const [modulus, setModulus] = useState(start.rebar_E !== undefined ? U.show(start.rebar_E, "modulus") : "");
  const barTexts = (b?: CrackingBars): BarTexts => ({ on: !!b, area: b ? U.show(b.bar_area, "sectionArea") : "", spacing: b ? U.show(b.spacing, "sectionLength") : "" });
  const [top, setTop] = useState(() => barTexts(start.top));
  const [bottom, setBottom] = useState(() => barTexts(start.bottom));
  const [converge, setConverge] = useState<ConvergeBy>(convergeBy(start));
  const [stay, setStay] = useState(!!start.stay_cracked);
  const [triQuads, setTriQuads] = useState(!!start.triangles_as_quads);
  const [beams, setBeams] = useState(!!start.crack_beams);
  const [rigid, setRigid] = useState(!!start.rigid_vertical);
  const [combosOpen, setCombosOpen] = useState(false);
  // Beam covers to the bar centres: 60 mm when the settings have none.
  const defaultBeamCover = 0.06;
  const [beamCoverTop, setBeamCoverTop] = useState(U.show(start.beam_cover_top ?? defaultBeamCover, "sectionLength"));
  const [beamCoverBottom, setBeamCoverBottom] = useState(U.show(start.beam_cover_bottom ?? defaultBeamCover, "sectionLength"));
  // Designed floor bars: the slab design's combinations, the bars' yield strength (60 ksi, or 420 MPa, when new).
  const [designOn, setDesignOn] = useState(!!start.designed);
  const [designCombos, setDesignCombos] = useState<string[]>(start.designed?.combos ?? []);
  const [fy, setFy] = useState(U.show(start.designed?.fy ?? (U.system === "US" ? 60 * 6894.757 : 420000), "stress"));
  const [ignoreAxial, setIgnoreAxial] = useState(!!start.designed?.ignore_beneficial_axial);
  const [patternLive, setPatternLive] = useState(String(start.designed?.pattern_live_factor ?? 0.75));
  const [error, setError] = useState("");

  const read = (): Cracking => {
    const r = parseNumber(ratio);
    const [ct, cb, d] = [U.read(coverTop, "sectionLength", true), U.read(coverBottom, "sectionLength", true), U.read(diameter, "sectionLength")];
    const e = modulus.trim() ? U.read(modulus, "modulus") : undefined;
    if (r === null || ct === null || cb === null || d === null || e === null) throw new EditError("dlg.enterNumbers");
    const bars = (b: BarTexts): CrackingBars | undefined => {
      if (!b.on) return undefined;
      const [a, s] = [U.read(b.area, "sectionArea"), U.read(b.spacing, "sectionLength")];
      if (a === null || s === null) throw new EditError("dlg.enterNumbers");
      return { bar_area: a, spacing: s };
    };
    const c: Cracking = { min_tension_ratio: r, cover_top: ct, cover_bottom: cb, bar_diameter: d, ...(inner === "1" ? { inner } : {}) };
    if (e !== undefined) c.rebar_E = e;
    const [tb, bb] = [bars(top), bars(bottom)];
    if (tb) c.top = tb;
    if (bb) c.bottom = bb;
    if (converge === "story") c.by_story = true;
    if (converge === "strict") c.strict = true;
    if (stay) c.stay_cracked = true;
    if (triQuads) c.triangles_as_quads = true;
    if (rigid) c.rigid_vertical = true;
    if (designOn) {
      const f = U.read(fy, "stress");
      const plf = parseNumber(patternLive);
      if (f === null || plf === null || plf < 0) throw new EditError("dlg.enterNumbers");
      c.designed = { combos: designCombos, fy: f, ...(ignoreAxial ? { ignore_beneficial_axial: true } : {}) };
      // A file's phi stays; the pattern live load factor only when it is not the default.
      if (start.designed?.phi !== undefined) c.designed.phi = start.designed.phi;
      if (plf !== 0.75) c.designed.pattern_live_factor = plf;
    }
    if (beams) {
      c.crack_beams = true;
      const [bt, bb] = [U.read(beamCoverTop, "sectionLength", true), U.read(beamCoverBottom, "sectionLength", true)];
      if (bt === null || bb === null) throw new EditError("dlg.enterNumbers");
      c.beam_cover_top = bt;
      c.beam_cover_bottom = bb;
    }
    return c;
  };
  const apply = (ok: boolean) => {
    let c: Cracking;
    try {
      c = read();
    } catch (e) {
      return setError(errorText(e));
    }
    // Only how the cases converge changed, after a run: the cracked cases' results (and the combinations
    // using them) are deleted, the others stay, and the user is asked to run again.
    const s = useStore.getState();
    const before = s.model.cracking;
    const sameBars = (a: Cracking | undefined, b: Cracking) => {
      const { by_story: _a, strict: _b, stay_cracked: _f, triangles_as_quads: _i, ...x } = a ?? ({} as Cracking);
      const { by_story: _c, strict: _d, stay_cracked: _h, triangles_as_quads: _j, ...y } = b;
      // Field order does not matter (nested bars too).
      const canon = (v: unknown): unknown =>
        v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, canon((v as Record<string, unknown>)[k])])) : v;
      return JSON.stringify(canon(x)) === JSON.stringify(canon(y));
    };
    const onlyConvergence = !!s.results && !!before && sameBars(before, c) && (convergeBy(before) !== convergeBy(c) || !!before.stay_cracked !== !!c.stay_cracked || !!before.triangles_as_quads !== !!c.triangles_as_quads);
    if (s.edit((m) => setCracking(m, c), true, onlyConvergence)) {
      setError("");
      if (ok) close();
      if (onlyConvergence) void rerunCracked();
    }
  };
  const remove = () => {
    if (useStore.getState().edit((m) => setCracking(m, null))) close();
  };
  const barsRow = (key: "top" | "bottom", b: BarTexts, set: (b: BarTexts) => void) => (
    <div className="row">
      <label className="check">
        <input type="checkbox" checked={b.on} onChange={(e) => set({ ...b, on: e.target.checked })} /> {t(key === "top" ? "cr.topBars" : "cr.bottomBars")}
      </label>
      <NumberField label={t(key === "top" ? "cr.topArea" : "cr.bottomArea")} value={b.area} onChange={(v) => set({ ...b, area: v })} unit={U.label("sectionArea")} width={80} disabled={!b.on} />
      <NumberField label={t(key === "top" ? "cr.topSpacing" : "cr.bottomSpacing")} value={b.spacing} onChange={(v) => set({ ...b, spacing: v })} unit={U.label("sectionLength")} width={80} disabled={!b.on} />
    </div>
  );
  return (
    <Dialog
      title={t("cr.title")}
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>
            {t("dlg.ok")}
          </button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
          {model.cracking && <button onClick={remove}>{t("cr.remove")}</button>}
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <NumberField label={t("cr.coverTop")} value={coverTop} onChange={setCoverTop} unit={U.label("sectionLength")} />
      <NumberField label={t("cr.coverBottom")} value={coverBottom} onChange={setCoverBottom} unit={U.label("sectionLength")} />
      <NumberField label={t("cr.barDiameter")} value={diameter} onChange={setDiameter} unit={U.label("sectionLength")} />
      <label className="row">
        <span>{t("cr.inner")}</span>
        <select aria-label={t("cr.inner")} value={inner} onChange={(e) => setInner(e.target.value as "1" | "2")}>
          <option value="1">{t("cr.dir1")}</option>
          <option value="2">{t("cr.dir2")}</option>
        </select>
      </label>
      <NumberField label={t("cr.minRatio")} value={ratio} onChange={setRatio} />
      <NumberField label={modulusLabel(U)} value={modulus} onChange={setModulus} unit={U.label("modulus")} />
      <h4>{t("cr.bars")}</h4>
      {barsRow("top", top, setTop)}
      {barsRow("bottom", bottom, setBottom)}
      <p className="hint">{t("cr.hint")}</p>
      <h4>{t("cr.designed")}</h4>
      <label className="check">
        <input type="checkbox" checked={designOn} onChange={(e) => setDesignOn(e.target.checked)} /> {t("cr.designedOn")}
      </label>
      <div className="row">
        <button disabled={!designOn} onClick={() => setCombosOpen(true)}>
          {t("cr.designCombosOpen")}
        </button>
        <span className="hint note">{designCombos.length ? designCombos.join(", ") : t("cr.designCombosNone")}</span>
      </div>
      {combosOpen && (
        <DesignCombosWindow
          ids={[...model.load_combinations.map((x) => x.id), ...model.load_cases.filter((x) => !x.cracked).map((x) => x.id)]}
          initial={designCombos}
          onOk={(ids) => {
            setDesignCombos(ids);
            setCombosOpen(false);
          }}
          onClose={() => setCombosOpen(false)}
        />
      )}
      <NumberField label={t("cr.designFy")} value={fy} onChange={setFy} unit={U.label("stress")} disabled={!designOn} />
      <label className="check">
        <input type="checkbox" checked={ignoreAxial} disabled={!designOn} onChange={(e) => setIgnoreAxial(e.target.checked)} /> {t("cr.designIgnoreAxial")}
      </label>
      <NumberField label={t("cr.patternLive")} value={patternLive} onChange={setPatternLive} disabled={!designOn} />
      <p className="hint">{t("cr.designedHint")}</p>
      <h4>{t("cr.beams")}</h4>
      <label className="check">
        <input type="checkbox" checked={beams} onChange={(e) => setBeams(e.target.checked)} /> {t("cr.crackBeams")}
      </label>
      <NumberField label={t("cr.beamCoverTop")} value={beamCoverTop} onChange={setBeamCoverTop} unit={U.label("sectionLength")} disabled={!beams} />
      <NumberField label={t("cr.beamCoverBottom")} value={beamCoverBottom} onChange={setBeamCoverBottom} unit={U.label("sectionLength")} disabled={!beams} />
      <p className="hint">{t("cr.beamsHint")}</p>
      <h4>{t("cr.vertical")}</h4>
      <label className="check">
        <input type="checkbox" checked={rigid} onChange={(e) => setRigid(e.target.checked)} /> {t("cr.rigidVertical")}
      </label>
      <p className="hint">{t("cr.rigidVerticalHint")}</p>
      <h4>{t("cr.convergence")}</h4>
      <label className="row">
        <span>{t("cr.convergeBy")}</span>
        <select aria-label={t("cr.convergeBy")} value={converge} onChange={(e) => setConverge(e.target.value as ConvergeBy)}>
          <option value="global">{t("cr.convGlobal")}</option>
          <option value="story">{t("cr.convStory")}</option>
          <option value="strict">{t("cr.convStrict")}</option>
        </select>
      </label>
      <label className="check">
        <input type="checkbox" checked={stay} onChange={(e) => setStay(e.target.checked)} /> {t("cr.stayCracked")}
      </label>
      <label className="check">
        <input type="checkbox" checked={triQuads} onChange={(e) => setTriQuads(e.target.checked)} /> {t("cr.triQuads")}
      </label>
      <p className="hint">{t("cr.convergeHint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

/**
 * The design combinations, a list with extended selection: a click selects one row, Ctrl+click adds or removes
 * a row, Shift+click selects the range from the last clicked row (with Ctrl, adds it). The selected rows are the
 * design combinations.
 */
function DesignCombosWindow(props: { ids: string[]; initial: string[]; onOk(ids: string[]): void; onClose(): void }) {
  const { ids } = props;
  const [picked, setPicked] = useState<string[]>(() => props.initial.filter((id) => ids.includes(id)));
  const [anchor, setAnchor] = useState<string | null>(null);
  const pick = (id: string, e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) => {
    const add = e.ctrlKey || e.metaKey;
    if (e.shiftKey && anchor) {
      const [i, j] = [ids.indexOf(anchor), ids.indexOf(id)].sort((x, y) => x - y);
      const range = ids.slice(i, j + 1);
      setPicked((p) => (add ? [...new Set([...p, ...range])] : range));
      return;
    }
    setAnchor(id);
    setPicked((p) => (add ? (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]) : [id]));
  };
  // In the list's order.
  const ok = () => props.onOk(ids.filter((id) => picked.includes(id)));
  return (
    <Dialog
      title={t("cr.designCombos")}
      onClose={props.onClose}
      buttons={
        <>
          <button onClick={() => setPicked([...ids])}>{t("cr.selectAll")}</button>
          <button onClick={() => setPicked([])}>{t("cr.selectNone")}</button>
          <button className="primary" onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={props.onClose}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <table className="data run-cases" role="listbox" aria-multiselectable="true" aria-label={t("cr.designCombos")}>
        <tbody>
          {ids.map((id) => (
            <tr key={id} role="option" aria-selected={picked.includes(id)} className={picked.includes(id) ? "picked" : undefined} onClick={(e) => pick(id, e)}>
              <td>{id}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="hint">{t("cr.designCombosHint")}</p>
    </Dialog>
  );
}

/** After the convergence choice changed: deletes the cracked cases' results and offers to run again. */
async function rerunCracked() {
  const s = useStore.getState();
  const ids = s.model.load_cases.filter((c) => c.cracked).map((c) => c.id);
  if (!ids.length) return;
  await deleteCaseResults(ids);
  if (await backend.confirm(t("cr.rerunAsk", { list: ids.join(", ") }), t("cr.rerunTitle"))) await runAnalysis();
}

/** The bar modulus field's label: its default (29,000 ksi) in the model's display unit, beside which it stands. */
export function modulusLabel(U: UnitFormat): string {
  const v = Math.round(U.value(REBAR_E_DEFAULT, "modulus")).toLocaleString(getLang() === "id" ? "id-ID" : "en-US");
  return t("cr.modulus", { value: `${v} ${U.label("modulus")}` });
}

/** Assign > Shell > Floor Cracking: whether the selected floors are considered in cracked load cases. */
export function AreaCrackingDialog() {
  const model = useStore((s) => s.model);
  const areas = useStore((s) => s.selection.areas);
  const own = areas.map((id) => model.areas.find((a) => a.id === id));
  const values = new Set(own.map((a) => a?.cracking !== false));
  // Selected areas the cracked cases leave as they are whatever the choice (walls, membranes, decks, ...).
  const never = own.filter((a) => a && !canCrack(model, a)).length;
  const [consider, setConsider] = useState(own[0]?.cracking !== false);
  const apply = (ok: boolean) => {
    if (useStore.getState().edit((m) => setAreaCracking(m, areas, consider)) && ok) close();
  };
  return (
    <Dialog
      title={tn("fc.title", areas.length)}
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
      <label className="check">
        <input type="checkbox" checked={consider} onChange={(e) => setConsider(e.target.checked)} /> {t("fc.consider")}
      </label>
      {values.size > 1 && <p className="hint note">{t("fc.mixed")}</p>}
      {never > 0 && <p className="hint note">{t("fc.cannot", { n: never, total: areas.length })}</p>}
      <p className="hint">{t("fc.hint")}</p>
    </Dialog>
  );
}

/** Assign > Frame > Beam Cracking: whether the selected beams are considered in cracked load cases. */
export function FrameCrackingDialog() {
  const model = useStore((s) => s.model);
  const frames = useStore((s) => s.selection.frames);
  const own = frames.map((id) => model.frames.find((f) => f.id === id));
  const values = new Set(own.map((f) => f?.cracking !== false));
  const [consider, setConsider] = useState(own[0]?.cracking !== false);
  const apply = (ok: boolean) => {
    if (useStore.getState().edit((m) => setFrameCracking(m, frames, consider)) && ok) close();
  };
  return (
    <Dialog
      title={tn("bc.title", frames.length)}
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
      <label className="check">
        <input type="checkbox" checked={consider} onChange={(e) => setConsider(e.target.checked)} /> {t("fc.consider")}
      </label>
      {values.size > 1 && <p className="hint note">{t("bc.mixed")}</p>}
      <p className="hint">{t(model.cracking?.crack_beams ? "bc.hint" : "bc.hintOff")}</p>
    </Dialog>
  );
}
