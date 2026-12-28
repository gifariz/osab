// File > New Model, in three steps: Model Initialization (saved defaults, settings from a model file, or built-in
// settings: display units and the region of the default materials), then New Model Quick Templates (the grid and
// the stories, uniform or custom, and a template), then the template's own window where it has options.

import { useState } from "react";

import { t, type Key } from "../../i18n";
import { errorText } from "../../i18n/editError";
import { createModelFrom } from "../../actions";
import { backend } from "../../ipc/backend";
import { parseSpacings } from "../../model/grid";
import { newModel, type MaterialRegion } from "../../model/ops";
import { TEMPLATES, applyTemplate, defaultOptions, hasOptions, withTemplateSections, type TemplateKind, type TemplateOptions } from "../../model/templates";
import type { Model } from "../../model/types";
import { usePrefs } from "../../state/prefs";
import { useStore } from "../../state/store";
import { unitFormat } from "../../units/display";
import { unitSystemOf, type UnitSystem } from "../../units/units";
import { Dialog, NumberField } from "../Dialog";
import { UnitSystemSelect } from "./ModelDialogs";

const close = () => useStore.getState().openDialog(null);

type Step = "init" | "grid" | "template";
type Init = "saved" | "file" | "builtin";

/** The definitions a model file gives a new model (Use Settings from a Model File). */
function definitionsFrom(file: Model, base: Model): Model {
  const m: Model = structuredClone(base);
  m.materials = structuredClone(file.materials);
  m.sections = structuredClone(file.sections);
  m.area_sections = structuredClone(file.area_sections);
  m.load_patterns = file.load_patterns.map((p) => ({ ...structuredClone(p), node_loads: [], frame_loads: [], area_loads: [] }));
  m.load_cases = structuredClone(file.load_cases);
  m.load_combinations = structuredClone(file.load_combinations);
  for (const k of ["mass_source", "mass_sources", "modal", "modal_cases", "diaphragms", "line_spring_props", "area_spring_props", "link_properties", "cracking", "mesh", "angle_limits", "beam_torsion_factor"] as const) {
    if (file[k] !== undefined) (m as unknown as Record<string, unknown>)[k] = structuredClone(file[k]);
    else delete (m as unknown as Record<string, unknown>)[k];
  }
  m.gui = { ...m.gui, ...(file.gui?.sectionShapes ? { sectionShapes: structuredClone(file.gui.sectionShapes) } : {}), ...(file.gui?.units ? { units: file.gui.units } : {}) };
  return m;
}

export function NewModelDialog() {
  const defaults = usePrefs((p) => p.modelDefaults);
  const [step, setStep] = useState<Step>("init");
  const [init, setInit] = useState<Init>(defaults ? "saved" : "builtin");
  const [units, setUnits] = useState<UnitSystem>(() => defaults?.units ?? unitSystemOf(useStore.getState().model.gui?.units));
  const [region, setRegion] = useState<MaterialRegion>(defaults?.region ?? "us");
  const [remember, setRemember] = useState(false);
  const [fromFile, setFromFile] = useState<{ model: Model; name: string } | null>(null);
  // Grid and stories.
  const [uniformGrid, setUniformGrid] = useState(true);
  const [nx, setNx] = useState("4");
  const [ny, setNy] = useState("4");
  const [sx, setSx] = useState("");
  const [sy, setSy] = useState("");
  const [xs, setXs] = useState("6");
  const [ys, setYs] = useState("6");
  const [simpleStories, setSimpleStories] = useState(true);
  const [stories, setStories] = useState("4");
  const [typical, setTypical] = useState("");
  const [bottom, setBottom] = useState("");
  const [zs, setZs] = useState("4");
  const [template, setTemplate] = useState<TemplateKind>("grid");
  const [options, setOptions] = useState<TemplateOptions | null>(null);
  const [base, setBase] = useState<Model | null>(null);
  const [error, setError] = useState("");

  const sys = init === "file" && fromFile ? unitSystemOf(fromFile.model.gui?.units) : init === "saved" && defaults ? defaults.units : units;
  const U = unitFormat(sys);
  const len = (v: number) => U.show(v, "distance");
  // Default lengths in the units chosen (8 m spacings, 3 m stories in SI; 30 ft and 12 ft in US units).
  const us = sys === "US";
  const dflt = { spacing: us ? 9.144 : 8, story: us ? 3.6576 : 3 };

  const initOk = async () => {
    setError("");
    if (init === "file") {
      // Only its definitions are taken: the results kept stay those of the model on screen.
      const f = await backend.openModel(undefined, false);
      if (!f) return;
      setFromFile({ model: f.model, name: f.name });
    }
    if (init === "builtin" && remember) usePrefs.getState().set({ modelDefaults: { units, region } });
    setSx(len(dflt.spacing));
    setSy(len(dflt.spacing));
    setTypical(len(dflt.story));
    setBottom(len(dflt.story));
    setStep("grid");
  };

  /** The new model (before its template): the grid and stories, the definitions as initialized. */
  const makeBase = (): Model | null => {
    const read = (s: string) => U.read(s, "distance");
    const spacings = (text: string) => {
      const v = parseSpacings(text);
      return v && v.map((x) => read(String(x)) ?? NaN);
    };
    let x: number[] | null;
    let y: number[] | null;
    if (uniformGrid) {
      const [a, b] = [Number(nx), Number(ny)];
      const [da, db] = [read(sx), read(sy)];
      if (!(Number.isInteger(a) && Number.isInteger(b) && a >= 1 && b >= 1 && a <= 200 && b <= 200 && da && db && da > 0 && db > 0)) return null;
      x = Array(a - 1).fill(da);
      y = Array(b - 1).fill(db);
    } else {
      x = spacings(xs);
      y = spacings(ys);
    }
    let z: number[] | null;
    if (simpleStories) {
      const n = Number(stories);
      const [h, h0] = [read(typical), read(bottom)];
      if (!(Number.isInteger(n) && n >= 1 && n <= 300 && h && h0 && h > 0 && h0 > 0)) return null;
      z = [h0, ...Array(n - 1).fill(h)];
    } else z = spacings(zs);
    if (!x || !y || !z || [...x, ...y, ...z].some((v) => !Number.isFinite(v))) return null;
    const regionNow = init === "saved" && defaults ? defaults.region : region;
    const m = newModel({ xSpacings: x, ySpacings: y, storyHeights: z, units: sys, region: regionNow });
    return init === "file" && fromFile ? definitionsFrom(fromFile.model, m) : m;
  };

  const gridOk = async () => {
    setError("");
    const m = makeBase();
    if (!m) return setError(t("md2.spacingsError"));
    if (!hasOptions(template)) {
      if (await createModelFrom(applyTemplate(m, template, defaultOptions(m, template)))) close();
      return;
    }
    const withSections = withTemplateSections(m);
    setBase(withSections);
    setOptions(defaultOptions(withSections, template));
    setStep("template");
  };

  const templateOk = async () => {
    if (!base || !options) return;
    try {
      if (await createModelFrom(applyTemplate(base, template, options))) close();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const buttons = (ok: () => void, back?: () => void) => (
    <>
      {back && <button onClick={back}>{t("nm.back")}</button>}
      <button className="primary" onClick={ok}>
        {t("dlg.ok")}
      </button>
      <button onClick={close}>{t("dlg.cancel")}</button>
    </>
  );

  if (step === "init")
    return (
      <Dialog title={t("nm.initTitle")} buttons={buttons(() => void initOk())}>
        <div className="radio-list" role="radiogroup" aria-label={t("nm.initOptions")}>
          <label>
            <input type="radio" name="nm-init" checked={init === "saved"} disabled={!defaults} onChange={() => setInit("saved")} /> {t("nm.saved")}
          </label>
          {defaults && <p className="hint note">{t("nm.savedAre", { units: t(`units.${defaults.units}` as Key), region: t(`nm.region.${defaults.region}` as Key) })}</p>}
          <label>
            <input type="radio" name="nm-init" checked={init === "file"} onChange={() => setInit("file")} /> {t("nm.file")}
          </label>
          <label>
            <input type="radio" name="nm-init" checked={init === "builtin"} onChange={() => setInit("builtin")} /> {t("nm.builtin")}
          </label>
        </div>
        <fieldset disabled={init !== "builtin"} className="nm-builtin">
          <UnitSystemSelect value={units} onChange={setUnits} />
          <label className="row">
            <span>{t("nm.regionLabel")}</span>
            <select aria-label={t("nm.regionLabel")} value={region} onChange={(e) => setRegion(e.target.value as MaterialRegion)}>
              <option value="us">{t("nm.region.us")}</option>
              <option value="metric">{t("nm.region.metric")}</option>
            </select>
          </label>
          <label className="check">
            <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} /> {t("nm.remember")}
          </label>
        </fieldset>
        <p className="hint">{t("nm.initHint")}</p>
        {error && <p className="error">{error}</p>}
      </Dialog>
    );

  if (step === "grid")
    return (
      <Dialog title={t("nm.templatesTitle")} wide buttons={buttons(() => void gridOk(), () => setStep("init"))}>
        {fromFile && <p className="hint note">{t("nm.fromFile", { name: fromFile.name })}</p>}
        <div className="nm-dims">
          <fieldset>
            <legend>{t("nm.gridDims", { unit: U.label("distance") })}</legend>
            <label className="check">
              <input type="radio" name="nm-grid" checked={uniformGrid} onChange={() => setUniformGrid(true)} /> {t("nm.uniformGrid")}
            </label>
            <NumberField label={t("nm.linesX")} value={nx} onChange={setNx} width={70} disabled={!uniformGrid} />
            <NumberField label={t("nm.linesY")} value={ny} onChange={setNy} width={70} disabled={!uniformGrid} />
            <NumberField label={t("nm.spacingX")} value={sx} onChange={setSx} width={70} disabled={!uniformGrid} />
            <NumberField label={t("nm.spacingY")} value={sy} onChange={setSy} width={70} disabled={!uniformGrid} />
            <label className="check">
              <input type="radio" name="nm-grid" checked={!uniformGrid} onChange={() => setUniformGrid(false)} /> {t("nm.customGrid")}
            </label>
            <NumberField label={t("md2.xSpacings")} value={xs} onChange={setXs} width={140} disabled={uniformGrid} />
            <NumberField label={t("md2.ySpacings")} value={ys} onChange={setYs} width={140} disabled={uniformGrid} />
          </fieldset>
          <fieldset>
            <legend>{t("nm.storyDims", { unit: U.label("distance") })}</legend>
            <label className="check">
              <input type="radio" name="nm-story" checked={simpleStories} onChange={() => setSimpleStories(true)} /> {t("nm.simpleStories")}
            </label>
            <NumberField label={t("nm.stories")} value={stories} onChange={setStories} width={70} disabled={!simpleStories} />
            <NumberField label={t("nm.typical")} value={typical} onChange={setTypical} width={70} disabled={!simpleStories} />
            <NumberField label={t("nm.bottom")} value={bottom} onChange={setBottom} width={70} disabled={!simpleStories} />
            <label className="check">
              <input type="radio" name="nm-story" checked={!simpleStories} onChange={() => setSimpleStories(false)} /> {t("nm.customStories")}
            </label>
            <NumberField label={t("md2.storyHeights")} value={zs} onChange={setZs} width={140} disabled={simpleStories} />
            <p className="hint">{t("md2.newHint", { unit: U.label("distance") })}</p>
          </fieldset>
        </div>
        <fieldset>
          <legend>{t("nm.addObjects")}</legend>
          <div className="nm-templates" role="radiogroup" aria-label={t("nm.template")}>
            {TEMPLATES.map((k) => (
              <button key={k} role="radio" aria-checked={template === k} className={template === k ? "nm-tile active" : "nm-tile"} onClick={() => setTemplate(k)} onDoubleClick={() => void gridOk()}>
                <TemplateIcon kind={k} />
                <span>{t(`nm.t.${k}` as Key)}</span>
              </button>
            ))}
          </div>
        </fieldset>
        {error && <p className="error">{error}</p>}
      </Dialog>
    );

  // The template's own window.
  const o = options!;
  const m = base!;
  const set = (patch: Partial<TemplateOptions>) => setOptions({ ...o, ...patch });
  const lenField = (label: Key, v: number, put: (x: number) => void) => (
    <NumberField label={t(label)} value={len(v)} onChange={(s) => {
      const x = U.read(s, "distance");
      if (x !== null) put(x);
    }} width={70} unit={U.label("distance")} />
  );
  const steel = template === "steelDeck" || template === "staggeredTruss";
  const pick = (label: Key, value: string, list: string[], put: (v: string) => void) => (
    <label className="row">
      <span>{t(label)}</span>
      <select aria-label={t(label)} value={value} onChange={(e) => put(e.target.value)}>
        {list.map((id) => (
          <option key={id} value={id}>
            {id}
          </option>
        ))}
      </select>
    </label>
  );
  const sections = m.sections.map((s) => s.id);
  const floors = m.area_sections.map((s) => s.id);
  const patterns = m.load_patterns.map((p) => p.id);
  const q = U.label("forcePerArea");
  return (
    <Dialog title={t("nm.optionsTitle", { name: t(`nm.t.${template}` as Key) })} wide buttons={buttons(() => void templateOk(), () => setStep("grid"))}>
      <div className="nm-options">
        <fieldset>
          <legend>{t("nm.overhangs")}</legend>
          {lenField("nm.ohLeft", o.overhang.left, (x) => set({ overhang: { ...o.overhang, left: x } }))}
          {lenField("nm.ohRight", o.overhang.right, (x) => set({ overhang: { ...o.overhang, right: x } }))}
          {lenField("nm.ohBottom", o.overhang.bottom, (x) => set({ overhang: { ...o.overhang, bottom: x } }))}
          {lenField("nm.ohTop", o.overhang.top, (x) => set({ overhang: { ...o.overhang, top: x } }))}
        </fieldset>
        <fieldset>
          <legend>{t("nm.sections")}</legend>
          {pick("nm.column", o.column, sections, (v) => set({ column: v }))}
          {(steel || template === "twoWay" || template === "flatSlabBeams") && pick("nm.beam", o.beam, sections, (v) => set({ beam: v }))}
          {(template === "steelDeck" || template === "waffle" || template === "twoWay" || template === "staggeredTruss") &&
            pick(template === "staggeredTruss" ? "nm.truss" : steel ? "nm.secondary" : "nm.rib", o.secondary, sections, (v) => set({ secondary: v }))}
          {pick("nm.floor", o.floor, floors, (v) => set({ floor: v }))}
        </fieldset>
        {(template === "steelDeck" || template === "twoWay" || template === "waffle") && (
          <fieldset>
            <legend>{t(template === "steelDeck" ? "nm.secondaryBeams" : "nm.ribs")}</legend>
            {template !== "waffle" && (
              <label className="check">
                <input type="checkbox" checked={o.secondaryOn} onChange={(e) => set({ secondaryOn: e.target.checked })} /> {t(template === "steelDeck" ? "nm.secondaryBeams" : "nm.ribbed")}
              </label>
            )}
            {template !== "waffle" && (
              <label className="row">
                <span>{t("nm.direction")}</span>
                <select aria-label={t("nm.direction")} value={o.secondaryDir} onChange={(e) => set({ secondaryDir: e.target.value as "X" | "Y" })}>
                  <option value="X">X</option>
                  <option value="Y">Y</option>
                </select>
              </label>
            )}
            <label className="check">
              <input type="radio" name="nm-sec" checked={o.secondaryBy === "spacing"} onChange={() => set({ secondaryBy: "spacing" })} /> {t("nm.maxSpacing")}
            </label>
            {lenField("nm.spacing", o.secondarySpacing, (x) => set({ secondarySpacing: x }))}
            <label className="check">
              <input type="radio" name="nm-sec" checked={o.secondaryBy === "number"} onChange={() => set({ secondaryBy: "number" })} /> {t("nm.number")}
            </label>
            <NumberField label={t("nm.numberPerBay")} value={String(o.secondaryNumber)} onChange={(s) => Number(s) >= 1 && set({ secondaryNumber: Math.round(Number(s)) })} width={60} />
          </fieldset>
        )}
        {steel && (
          <fieldset>
            <legend>{t("nm.momentFrame")}</legend>
            {(["none", "perimeter", "intersecting"] as const).map((k) => (
              <label key={k} className="check">
                <input type="radio" name="nm-mf" checked={o.momentFrame === k} onChange={() => set({ momentFrame: k })} /> {t(`nm.mf.${k}` as Key)}
              </label>
            ))}
          </fieldset>
        )}
        <fieldset>
          <legend>{t("nm.loads")}</legend>
          {pick("nm.deadPattern", o.deadPattern, patterns, (v) => set({ deadPattern: v }))}
          <NumberField label={t("nm.dead")} value={U.show(o.dead, "forcePerArea")} onChange={(s) => { const x = U.read(s, "forcePerArea"); if (x !== null) set({ dead: x }); }} width={70} unit={q} />
          {pick("nm.livePattern", o.livePattern, patterns, (v) => set({ livePattern: v }))}
          <NumberField label={t("nm.live")} value={U.show(o.live, "forcePerArea")} onChange={(s) => { const x = U.read(s, "forcePerArea"); if (x !== null) set({ live: x }); }} width={70} unit={q} />
        </fieldset>
        <fieldset>
          <legend>{t("nm.restraints")}</legend>
          {(["none", "pinned", "fixed"] as const).map((k) => (
            <label key={k} className="check">
              <input type="radio" name="nm-r" checked={o.restraint === k} onChange={() => set({ restraint: k })} /> {t(`nm.r.${k}` as Key)}
            </label>
          ))}
        </fieldset>
        <fieldset>
          <legend>{t("nm.diaphragm")}</legend>
          {(["rigid", "semi", "none"] as const).map((k) => (
            <label key={k} className="check">
              <input type="radio" name="nm-d" checked={o.diaphragm === k} onChange={() => set({ diaphragm: k })} /> {t(`nm.d.${k}` as Key)}
            </label>
          ))}
        </fieldset>
      </div>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

/** A template's small picture (a plan sketch). */
function TemplateIcon({ kind }: { kind: TemplateKind }) {
  const lines: string[] = [];
  const box = "M6 6h36v36h-36z";
  if (kind !== "blank") lines.push(box);
  if (kind === "grid") for (const v of [15, 24, 33]) lines.push(`M${v} 6v36M6 ${v}h36`);
  if (kind === "steelDeck") for (const v of [12, 18, 30, 36]) lines.push(`M6 ${v}h36`);
  if (kind === "staggeredTruss") lines.push("M6 6l9 36l9-36l9 36l9-36");
  if (kind === "waffle") for (let v = 10; v < 42; v += 4) lines.push(`M${v} 6v36M6 ${v}h36`);
  if (kind === "twoWay") lines.push("M24 6v36M6 24h36");
  return (
    <svg width="48" height="48" viewBox="0 0 48 48" aria-hidden="true" className="nm-icon">
      {kind === "blank" && <rect x="6" y="6" width="36" height="36" fill="currentColor" opacity="0.08" />}
      {(kind === "flatSlab" || kind === "flatSlabBeams" || kind === "waffle") && [6, 24, 42].flatMap((x) => [6, 24, 42].map((y) => <rect key={`${x}-${y}`} x={x - 3} y={y - 3} width="6" height="6" fill="currentColor" />))}
      {kind === "flatSlabBeams" && <path d={box} fill="none" stroke="currentColor" strokeWidth="3" />}
      <path d={lines.join("")} fill="none" stroke="currentColor" strokeWidth="1.2" />
    </svg>
  );
}
