// Define menu: materials, frame sections.

import { useEffect, useRef, useState } from "react";

import { t, type Key } from "../../i18n";
import { errorText } from "../../i18n/editError";

import { deleteMaterial, deleteSection, upsertMaterial, upsertSection } from "../../model/ops";
import { onlyReadBack } from "../../model/readBack";
import { DEFAULT_BAR_E, creepPhi, fcmMpaFromFc, modulusAtAge, shrinkageStrain } from "../../model/creep";
import { bilinearPoints, manderPoints, validateNonlinearPoints, wallSectionsUsingMaterial } from "../../model/materialCurves";
import type { SectionProps } from "../../model/sections";
import { OPTIONAL_LENGTHS, SHAPES, defaultShape, sectionShape, type FlagKey, type LengthKey, type ShapeKind, type ShapeSpec } from "../../model/sectionShapes";
import { backend, type ShapeProps } from "../../ipc/backend";
import { type BeamBars, FRAME_MODIFIERS, type FrameModifiers, type Material, type MaterialTime, type MaterialType, type Model, type NonlinearMaterial, type Section, type SectionReinforcement, type TimeCode } from "../../model/types";
import { MATERIAL_TYPES, STRENGTHS, materialType } from "../../model/materials";
import { inputNumber } from "../../units/numbers";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import type { Quantity } from "../../units/units";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { SectionModifiers, modifierTexts, readModifierTexts } from "./ModifierDialogs";
import { NonprismaticFields, readSegments, segmentRows, segmentSections } from "./NonprismaticFields";

const close = () => useStore.getState().openDialog(null);

/** The item the dialog was opened on (e.g. double-clicked in the explorer), else the first one. */
export const initialItem = (list: { id: string }[]) => {
  const item = useStore.getState().dialogItem;
  return list.some((x) => x.id === item) ? item : (list[0]?.id ?? null);
};

/** A list on the left, a form on the right; `null` selection = adding a new item. */
export function ListPicker(props: {
  items: string[];
  selected: string | null;
  onSelect(id: string | null): void;
  label: string;
  /** Optional display label for each item id in the list (defaults to the id itself). */
  labelOf?: (id: string) => string;
  /** Deleting an item (it throws while the item is used): the list then offers Delete Unused. */
  remove?: (m: Model, id: string) => Model;
}) {
  const [unused, setUnused] = useState<{ ids: string[]; ticked: Set<string> } | null>(null);
  const remove = props.remove;
  // The items nothing uses: those a delete accepts.
  const findUnused = () => {
    const m = useStore.getState().model;
    return props.items.filter((id) => {
      try {
        remove!(m, id);
        return true;
      } catch {
        return false;
      }
    });
  };
  if (unused && remove) {
    const toggle = (id: string) => {
      const ticked = new Set(unused.ticked);
      if (ticked.has(id)) ticked.delete(id);
      else ticked.add(id);
      setUnused({ ...unused, ticked });
    };
    const del = () => {
      const ids = unused.ids.filter((id) => unused.ticked.has(id));
      if (ids.length && useStore.getState().edit((m) => ids.reduce((acc, id) => remove(acc, id), m))) {
        if (props.selected && ids.includes(props.selected)) props.onSelect(props.items.find((x) => !ids.includes(x)) ?? null);
        useStore.getState().notify(t("df.deletedUnused", { n: ids.length, list: ids.join(", ") }));
      }
      setUnused(null);
    };
    return (
      <div className="list-picker unused-picker" role="group" aria-label={t("df.unusedList")}>
        <p className="hint note">{unused.ids.length ? t("df.unusedHint") : t("df.noUnused")}</p>
        <div className="unused-list">
          {unused.ids.map((id) => (
            <label key={id} className="check">
              <input type="checkbox" checked={unused.ticked.has(id)} onChange={() => toggle(id)} />
              {id}
            </label>
          ))}
        </div>
        <div className="unused-buttons">
          <button className="primary" disabled={!unused.ticked.size} onClick={del}>
            {t("df.deleteTicked", { n: unused.ticked.size })}
          </button>
          <button onClick={() => setUnused(null)}>{t("dlg.cancel")}</button>
        </div>
      </div>
    );
  }
  return (
    <div className="list-picker">
      <select size={8} aria-label={props.label} value={props.selected ?? ""} onChange={(e) => props.onSelect(e.target.value)}>
        {props.items.map((id) => (
          <option key={id} value={id}>
            {props.labelOf ? props.labelOf(id) : id}
          </option>
        ))}
      </select>
      <button onClick={() => props.onSelect(null)}>{t("dlg.addNew")}</button>
      {remove && (
        <button
          onClick={() => {
            const ids = findUnused();
            setUnused({ ids, ticked: new Set(ids) });
          }}
        >
          {t("df.deleteUnused")}
        </button>
      )}
    </div>
  );
}

export function MaterialsDialog() {
  const model = useStore((s) => s.model);
  const [selected, setSelected] = useState<string | null>(() => initialItem(model.materials));
  const current = model.materials.find((m) => m.id === selected);
  return (
    <Dialog title={t("df.materials")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("df.materials")} items={model.materials.map((m) => m.id)} selected={selected} onSelect={setSelected} remove={deleteMaterial} />
        <MaterialForm key={selected ?? "(new)"} material={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

/** Strengths by their usual symbols; the long names are the tooltips. */
const STRENGTH_SYMBOL = { fy: "Fy", fu: "Fu", fc: "f'c" } as const;

type CurveMode = "mander" | "bilinear" | "user";
type SteelHysteresis = "kinematic" | "takeda" | "isotropic" | "pivot";

const STEEL_HYSTERESIS: [SteelHysteresis, Key][] = [
  ["kinematic", "df.nlHysKinematic"],
  ["takeda", "df.nlHysTakeda"],
  ["isotropic", "df.nlHysIsotropic"],
  ["pivot", "df.nlHysPivot"],
];

function defaultCurveFor(type: MaterialType): CurveMode {
  return type === "concrete" ? "mander" : type === "steel" ? "bilinear" : "user";
}

function initialCurve(material: Material | undefined, type: MaterialType): CurveMode {
  const from = material?.nonlinear?.from;
  if (from?.curve === "mander") return "mander";
  if (from?.curve === "bilinear") return "bilinear";
  if (material?.nonlinear) return "user";
  return defaultCurveFor(type);
}

export interface MaterialTimeFormState {
  enabled: boolean;
  code: TimeCode;
  aging: boolean;
  creep: boolean;
  shrinkage: boolean;
  humidityPct: string;
  shrinkageStart: string;
  cementS: string;
  shrinkageCoeff: string;
}

export function initialMaterialTimeState(material?: Material): MaterialTimeFormState {
  const tm = material?.time;
  return {
    enabled: !!tm,
    code: tm?.code === "ceb-fip-2010" ? "ceb-fip-2010" : "ceb-fip-90",
    aging: tm?.aging === true,
    creep: tm?.creep === true,
    shrinkage: tm?.shrinkage === true,
    humidityPct: tm?.humidity !== undefined ? inputNumber(tm.humidity * 100) : "50",
    shrinkageStart: tm?.shrinkage_start !== undefined ? inputNumber(tm.shrinkage_start) : "0",
    cementS: tm?.cement_s !== undefined ? inputNumber(tm.cement_s) : "0.25",
    shrinkageCoeff: tm?.shrinkage_coefficient !== undefined ? inputNumber(tm.shrinkage_coefficient) : "5",
  };
}

export interface MaterialCoreInput {
  id: string;
  type: MaterialType;
  E: number;
  mode: "nu" | "G";
  v: number;
  weight: number;
  strengths: Partial<Record<"fy" | "fu" | "fc", number>>;
  fr?: number;
  nonlinear?: NonlinearMaterial;
  time: MaterialTimeFormState;
}

/** Pure builder behind Apply on the material form (exported for unit tests). */
export function buildMaterialFromForm(
  input: MaterialCoreInput,
  existing?: Material,
): { ok: true; material: Material } | { ok: false; error: string } {
  const mat: Material = { ...(existing ?? {}), id: input.id.trim(), type: input.type, E: input.E, weight: input.weight };
  // A material that gives both G and nu keeps the one not shown until E or the one shown changes.
  const other = input.mode === "nu" ? "G" : "nu";
  const untouched = existing && onlyReadBack([existing.E, existing[input.mode]], [input.E, input.v]);
  mat[input.mode] = input.v;
  if (!untouched) delete mat[other];
  for (const k of ["fy", "fu", "fc"] as const) {
    if (input.strengths[k] !== undefined) mat[k] = input.strengths[k];
    else delete mat[k];
  }
  if (input.type === "concrete" && input.fr !== undefined) mat.fr = input.fr;
  else delete mat.fr;
  // `undefined` clears a saved value; a missing key would keep it.
  mat.nonlinear = input.nonlinear;

  if (input.type === "concrete" && input.time.enabled) {
    const tm: MaterialTime = { code: input.time.code };
    if (input.time.aging) tm.aging = true;
    if (input.time.creep) tm.creep = true;
    if (input.time.shrinkage) tm.shrinkage = true;
    if (input.time.humidityPct.trim() !== "") {
      const h = parseNumber(input.time.humidityPct);
      if (h === null || h < 0 || h > 100) return { ok: false, error: t("df.timeHumidityErr") };
      const frac = h / 100;
      if (Math.abs(frac - 0.5) > 1e-12) tm.humidity = frac;
    }
    if (input.time.shrinkageStart.trim() !== "") {
      const ts = parseNumber(input.time.shrinkageStart);
      if (ts === null || ts < 0) return { ok: false, error: t("df.timeShrinkageStartErr") };
      if (ts !== 0) tm.shrinkage_start = ts;
    }
    // Strength gain follows the cement coefficient under both codes.
    if (input.time.cementS.trim() !== "") {
      const s = parseNumber(input.time.cementS);
      if (s === null || s <= 0) return { ok: false, error: t("df.timeCementSErr") };
      if (Math.abs(s - 0.25) > 1e-12) tm.cement_s = s;
    }
    if (input.time.code === "ceb-fip-90") {
      if (input.time.shrinkageCoeff.trim() !== "") {
        const sc = parseNumber(input.time.shrinkageCoeff);
        if (sc === null || sc < 0) return { ok: false, error: t("df.timeShrinkageCoeffErr") };
        if (Math.abs(sc - 5) > 1e-12) tm.shrinkage_coefficient = sc;
      }
    }
    mat.time = tm;
  } else if (input.type === "concrete" || !existing || materialType(existing) === "concrete") {
    mat.time = undefined;
  }
  return { ok: true, material: mat };
}

export type TimePlotKind = "creep" | "shrinkage" | "modulus";

/** Log-spaced curve samples [ageDays, value] for the material Time properties preview plot. */
export function sampleTimeCurve(
  kind: TimePlotKind,
  time: MaterialTime,
  E28: number,
  fcKnM2: number,
  hMm: number,
  t0Days: number,
): [number, number][] {
  const fcmMpa = fcmMpaFromFc(fcKnM2);
  const input = { time, hMm, fcmMpa };
  const tMin = kind === "creep" ? Math.max(t0Days, 0.5) : 1;
  const tMax = Math.max(10000, tMin * 10);
  const logMin = Math.log10(tMin);
  const logMax = Math.log10(tMax);
  const n = 80;
  const pts: [number, number][] = [];
  for (let i = 0; i <= n; i++) {
    const t = Math.pow(10, logMin + ((logMax - logMin) * i) / n);
    let y = 0;
    if (kind === "creep") y = creepPhi(input, t, t0Days);
    else if (kind === "shrinkage") y = shrinkageStrain(input, t) * 1e6;
    else y = modulusAtAge(E28, time, t);
    pts.push([t, y]);
  }
  return pts;
}

function ConcreteTimePlot({
  kind,
  points,
  yUnit,
}: {
  kind: TimePlotKind;
  points: [number, number][];
  yUnit: string;
}) {
  const [w, h, padL, padR, padT, padB] = [320, 156, 46, 10, 14, 24];
  const tMin = points[0][0];
  const tMax = points[points.length - 1][0];
  const logMin = Math.log10(tMin);
  const logMax = Math.log10(tMax);
  const ys = points.map((p) => p[1]);
  let yMin = Math.min(0, ...ys);
  let yMax = Math.max(0, ...ys);
  if (kind === "modulus") {
    yMin = Math.min(...ys) * 0.9;
    yMax = Math.max(...ys) * 1.05;
  } else if (kind === "shrinkage") {
    yMin = Math.min(0, ...ys) * 1.1;
    yMax = Math.max(0, ...ys) * 1.1;
  } else {
    yMin = 0;
    yMax = Math.max(...ys, 0.1) * 1.1;
  }
  if (Math.abs(yMax - yMin) < 1e-12) {
    yMin -= 1;
    yMax += 1;
  }
  const x = (t: number) => padL + ((w - padL - padR) * (Math.log10(t) - logMin)) / (logMax - logMin || 1);
  const y = (v: number) => padT + ((h - padT - padB) * (yMax - v)) / (yMax - yMin);
  const ticks = [1, 10, 100, 1000, 10000].filter((d) => d >= tMin * 0.999 && d <= tMax * 1.001);
  const fmtY = (v: number) => inputNumber(Number(v.toPrecision(3)));
  return (
    <svg className="spectrum-plot" width={w} height={h} viewBox={`0 0 ${w} ${h}`} role="img" aria-label={t("df.timePlotAria")}>
      <line x1={padL} y1={h - padB} x2={w - padR} y2={h - padB} className="axis" />
      <line x1={padL} y1={h - padB} x2={padL} y2={padT} className="axis" />
      <polyline points={points.map(([tVal, v]) => `${x(tVal).toFixed(1)},${y(v).toFixed(1)}`).join(" ")} className="curve" fill="none" />
      {ticks.map((d) => (
        <text key={d} x={x(d)} y={h - 6} textAnchor="middle">
          {d}
        </text>
      ))}
      <text x={w - padR} y={h - padB - 4} textAnchor="end">
        {t("df.timePlotXAxis")}
      </text>
      <text x={padL - 4} y={padT + 4} textAnchor="end">
        {fmtY(yMax)}
      </text>
      <text x={padL - 4} y={h - padB} textAnchor="end">
        {fmtY(yMin)}
      </text>
      {yUnit && (
        <text x={padL + 4} y={padT + 8}>
          {yUnit}
        </text>
      )}
    </svg>
  );
}

function MaterialForm({ material, onSaved }: { material?: Material; onSaved(id: string | null): void }) {
  const U = useUnits();
  const model = useStore((s) => s.model);
  const [id, setId] = useState(material?.id ?? "");
  const [E, setE] = useState(U.show(material?.E ?? 200e6, "modulus"));
  const useG = material?.G !== undefined && material?.nu === undefined;
  const [mode, setMode] = useState<"nu" | "G">(useG ? "G" : "nu");
  const [nu, setNu] = useState(inputNumber(material?.nu ?? 0.3));
  const [G, setG] = useState(U.show(material?.G ?? 80e6, "modulus"));
  const [weight, setWeight] = useState(U.show(material?.weight ?? 0, "weightPerVolume"));
  const initialType: MaterialType = material ? materialType(material) : "steel";
  const [type, setType] = useState<MaterialType>(initialType);
  // Strengths as typed; blank = not given.
  const [strengths, setStrengths] = useState(() => ({ fy: U.show(material?.fy, "stress"), fu: U.show(material?.fu, "stress"), fc: U.show(material?.fc, "stress") }));
  // Concrete: the modulus of rupture for cracked cases; blank = from f'c.
  const [fr, setFr] = useState(U.show(material?.fr, "stress"));
  // Concrete: time-dependent properties (creep, shrinkage and strength gain).
  const [timeState, setTimeState] = useState<MaterialTimeFormState>(() => initialMaterialTimeState(material));
  const [timePlotKind, setTimePlotKind] = useState<TimePlotKind>("creep");
  const [plotNotional, setPlotNotional] = useState(() => U.show(0.15, "sectionLength"));
  const [plotLoadAge, setPlotLoadAge] = useState("28");

  // Nonlinear curve state.
  const nl0 = material?.nonlinear;
  const usedByWall = material ? wallSectionsUsingMaterial(model, material.id) : [];
  const [nlUse, setNlUse] = useState(!!nl0);
  const [nlCurve, setNlCurve] = useState<CurveMode>(() => initialCurve(material, initialType));
  const [strainAtFc, setStrainAtFc] = useState(() => {
    const v = nl0?.from?.strain_at_fc;
    return typeof v === "number" ? inputNumber(v) : "0.002";
  });
  const [strainAtUltimate, setStrainAtUltimate] = useState(() => {
    const v = nl0?.from?.strain_at_ultimate;
    return typeof v === "number" ? inputNumber(v) : "0.006";
  });
  const [finalSlope, setFinalSlope] = useState(() => {
    const v = nl0?.from?.final_slope;
    return typeof v === "number" ? inputNumber(v) : "-0.1";
  });
  const [userRows, setUserRows] = useState<{ e: string; s: string }[]>(() =>
    nl0?.points?.length
      ? nl0.points.map(([e, s]) => ({ e: inputNumber(e), s: U.show(s, "stress") }))
      : [
          { e: "-0.002", s: U.show(-100e3, "stress") },
          { e: "0", s: "0" },
          { e: "0.002", s: U.show(100e3, "stress") },
        ],
  );
  const [selectedRow, setSelectedRow] = useState<number>(userRows.length - 1);
  const [nlHys, setNlHys] = useState<SteelHysteresis>(() => {
    const h = nl0?.hysteresis;
    return h === "takeda" || h === "isotropic" || h === "pivot" ? h : "kinematic";
  });
  const [energyFactor, setEnergyFactor] = useState(() => inputNumber(nl0?.energy_factor ?? 0));
  const [pivotTexts, setPivotTexts] = useState(() => ({
    alpha1: inputNumber(nl0?.pivot?.alpha1 ?? 10),
    alpha2: inputNumber(nl0?.pivot?.alpha2 ?? 10),
    beta1: inputNumber(nl0?.pivot?.beta1 ?? 0.5),
    beta2: inputNumber(nl0?.pivot?.beta2 ?? 0.5),
  }));
  const limitStates = model.limit_states ?? [];
  const [limitTexts, setLimitTexts] = useState<Record<string, { compression: string; tension: string }>>(() => {
    const out: Record<string, { compression: string; tension: string }> = {};
    for (const ls of limitStates) {
      const lim = nl0?.limits?.[ls.id];
      out[ls.id] = {
        compression: lim?.compression !== undefined ? inputNumber(lim.compression) : "",
        tension: lim?.tension !== undefined ? inputNumber(lim.tension) : "",
      };
    }
    return out;
  });

  const [error, setError] = useState("");

  const changeType = (next: MaterialType) => {
    setType(next);
    if (next === "concrete" && nlCurve === "bilinear") setNlCurve("mander");
    else if (next === "steel" && nlCurve === "mander") setNlCurve("bilinear");
    else if (next === "other" && nlCurve !== "user") setNlCurve("user");
  };

  const toggleNlUse = (checked: boolean) => {
    setNlUse(checked);
    if (checked && !nl0) setNlCurve(defaultCurveFor(type));
  };

  // Live preview of generated points for Mander and bilinear curves.
  const previewPoints: [number, number][] | null = (() => {
    if (!nlUse) return null;
    if (nlCurve === "mander") {
      const fcVal = strengths.fc.trim() ? U.read(strengths.fc, "stress") : null;
      const eVal = U.read(E, "modulus");
      const e0Val = parseNumber(strainAtFc);
      const euVal = parseNumber(strainAtUltimate);
      const fsVal = parseNumber(finalSlope);
      if (
        fcVal !== null &&
        fcVal > 0 &&
        eVal !== null &&
        eVal > 0 &&
        e0Val !== null &&
        e0Val > 0 &&
        e0Val <= 0.01 &&
        euVal !== null &&
        euVal > e0Val &&
        fsVal !== null &&
        eVal > fcVal / e0Val
      ) {
        return manderPoints(fcVal, e0Val, eVal, euVal, fsVal);
      }
      return null;
    }
    if (nlCurve === "bilinear") {
      const fyVal = strengths.fy.trim() ? U.read(strengths.fy, "stress") : null;
      const fuVal = strengths.fu.trim() ? U.read(strengths.fu, "stress") : null;
      const eVal = U.read(E, "modulus");
      if (fyVal !== null && fyVal > 0 && fuVal !== null && fuVal > 0 && eVal !== null && eVal > 0) {
        return bilinearPoints(fyVal, fuVal, eVal);
      }
      return null;
    }
    return null;
  })();

  const editAsUser = () => {
    const pts = previewPoints ?? nl0?.points ?? [];
    if (pts.length) {
      setUserRows(pts.map(([e, s]) => ({ e: inputNumber(e), s: U.show(s, "stress") })));
      setSelectedRow(pts.length - 1);
    }
    setNlCurve("user");
  };

  const addUserRow = () => {
    const next = [...userRows, { e: "", s: "" }];
    setUserRows(next);
    setSelectedRow(next.length - 1);
  };

  const deleteUserRow = () => {
    if (userRows.length <= 1) return;
    const idx = selectedRow >= 0 && selectedRow < userRows.length ? selectedRow : userRows.length - 1;
    const next = userRows.filter((_, i) => i !== idx);
    setUserRows(next);
    setSelectedRow(Math.min(idx, next.length - 1));
  };

  const save = () => {
    const e = U.read(E, "modulus");
    const v = mode === "nu" ? parseNumber(nu) : U.read(G, "modulus");
    const w = U.read(weight, "weightPerVolume", true);
    if (e === null || v === null || w === null) return setError(t("dlg.enterNumbers"));
    const given: Partial<Record<"fy" | "fu" | "fc", number>> = {};
    for (const k of STRENGTHS[type]) {
      if (!strengths[k].trim()) continue;
      const x = U.read(strengths[k], "stress");
      if (x === null) return setError(t("dlg.enterNumbers"));
      given[k] = x;
    }
    let frVal: number | undefined;
    if (type === "concrete" && fr.trim()) {
      const x = U.read(fr, "stress");
      if (x === null) return setError(t("dlg.enterNumbers"));
      frVal = x;
    }
    let nonlinear: NonlinearMaterial | undefined;
    if (nlUse) {
      let points: [number, number][];
      let from: Record<string, unknown> | undefined;
      if (nlCurve === "mander") {
        const fcVal = given.fc;
        if (fcVal === undefined || !(fcVal > 0)) return setError(t("df.nlNeedFc"));
        const e0Val = parseNumber(strainAtFc);
        if (e0Val === null || !(e0Val > 0 && e0Val <= 0.01)) return setError(t("df.nlStrainRange"));
        const euVal = parseNumber(strainAtUltimate);
        if (euVal === null || !(euVal > e0Val)) return setError(t("df.nlUltimateRange"));
        const fsVal = parseNumber(finalSlope);
        if (fsVal === null) return setError(t("df.nlSlopeRule"));
        if (!(e > fcVal / e0Val)) return setError(t("df.nlManderModulus"));
        points = manderPoints(fcVal, e0Val, e, euVal, fsVal);
        from = { curve: "mander", fc: fcVal, strain_at_fc: e0Val, strain_at_ultimate: euVal, final_slope: fsVal };
      } else if (nlCurve === "bilinear") {
        const fyVal = given.fy;
        const fuVal = given.fu;
        if (fyVal === undefined || fuVal === undefined || !(fyVal > 0) || !(fuVal > 0)) return setError(t("df.nlNeedFyFu"));
        points = bilinearPoints(fyVal, fuVal, e);
        from = { curve: "bilinear", fy: fyVal, fu: fuVal };
      } else {
        const parsed: [number, number][] = [];
        for (const row of userRows) {
          const ev = parseNumber(row.e);
          const sv = U.read(row.s, "stress");
          if (ev === null || sv === null) return setError(t("df.nlPointsRule"));
          parsed.push([ev, sv]);
        }
        if (!validateNonlinearPoints(parsed)) return setError(t("df.nlPointsRule"));
        points = parsed;
      }

      const hysteresis: NonlinearMaterial["hysteresis"] = type === "concrete" ? "concrete" : nlHys;
      const nl: NonlinearMaterial = { ...(nl0 ?? {}), points, hysteresis };
      if (from) nl.from = from;
      else delete nl.from;

      if (type === "concrete") {
        const ef = parseNumber(energyFactor, true);
        if (ef === null || ef < 0 || ef > 1) return setError(t("df.nlEnergyRange"));
        nl.energy_factor = ef;
        delete nl.pivot;
      } else {
        delete nl.energy_factor;
        if (hysteresis === "pivot") {
          const a1 = parseNumber(pivotTexts.alpha1);
          const a2 = parseNumber(pivotTexts.alpha2);
          const b1 = parseNumber(pivotTexts.beta1);
          const b2 = parseNumber(pivotTexts.beta2);
          if (a1 === null || a2 === null || b1 === null || b2 === null || !(a1 > 0 && a2 > 0 && b1 > 0 && b2 > 0)) {
            return setError(t("df.nlPivotPositive"));
          }
          nl.pivot = { alpha1: a1, alpha2: a2, beta1: b1, beta2: b2, eta: 0 };
        } else {
          delete nl.pivot;
        }
      }

      if (limitStates.length > 0) {
        const nextLimits: Record<string, { compression?: number; tension?: number }> = {};
        for (const ls of limitStates) {
          const row = limitTexts[ls.id];
          const cText = (row?.compression ?? "").trim();
          const tText = (row?.tension ?? "").trim();
          const entry: { compression?: number; tension?: number } = {};
          if (cText) {
            const cv = parseNumber(cText);
            if (cv === null || !(cv < 0)) return setError(t("df.nlLimitSign"));
            entry.compression = cv;
          }
          if (tText) {
            const tv = parseNumber(tText);
            if (tv === null || !(tv > 0)) return setError(t("df.nlLimitSign"));
            entry.tension = tv;
          }
          if (entry.compression !== undefined || entry.tension !== undefined) nextLimits[ls.id] = entry;
        }
        if (Object.keys(nextLimits).length > 0) nl.limits = nextLimits;
        else delete nl.limits;
      }
      nonlinear = nl;
    }

    const built = buildMaterialFromForm(
      { id, type, E: e, mode, v, weight: w, strengths: given, fr: frVal, nonlinear, time: timeState },
      material,
    );
    if (!built.ok) return setError(built.error);

    if (useStore.getState().edit((m) => upsertMaterial(m, material?.id ?? null, built.material))) {
      setError("");
      onSaved(built.material.id);
    }
  };
  const remove = () => {
    if (material && useStore.getState().edit((m) => deleteMaterial(m, material.id))) onSaved(null);
  };
  return (
    <div className="define-form">
      <h4>{material ? t("df.material", { id: material.id }) : t("df.newMaterial")}</h4>
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("df.materialType")}</span>
        <select aria-label={t("df.materialType")} value={type} onChange={(e) => changeType(e.target.value as MaterialType)}>
          {MATERIAL_TYPES.map(([k, label]) => (
            <option key={k} value={k}>
              {t(label)}
            </option>
          ))}
        </select>
      </label>
      <NumberField label={t("df.E")} value={E} onChange={setE} unit={U.label("modulus")} />
      <div className="radio-list horizontal">
        <label>
          <input type="radio" checked={mode === "nu"} onChange={() => setMode("nu")} /> {t("df.poisson")}
        </label>
        <label>
          <input type="radio" checked={mode === "G"} onChange={() => setMode("G")} /> {t("df.shearModulus")}
        </label>
      </div>
      {mode === "nu" ? (
        <NumberField label={t("df.nu")} value={nu} onChange={setNu} />
      ) : (
        <NumberField label={t("df.G")} value={G} onChange={setG} unit={U.label("modulus")} />
      )}
      <NumberField label={t("df.weight")} value={weight} onChange={setWeight} unit={U.label("weightPerVolume")} />
      {STRENGTHS[type].map((k) => (
        <NumberField key={k} label={STRENGTH_SYMBOL[k]} title={t(`df.${k}`)} value={strengths[k]} onChange={(x) => setStrengths({ ...strengths, [k]: x })} unit={U.label("stress")} />
      ))}
      {type === "concrete" && <NumberField label={t("df.frSymbol")} title={t("df.fr")} value={fr} onChange={setFr} unit={U.label("stress")} />}

      <fieldset className="nl-group">
        <legend>{t("df.nlGroup")}</legend>
        <label className={usedByWall.length ? "check disabled" : "check"}>
          <input type="checkbox" checked={nlUse} disabled={usedByWall.length > 0} onChange={(e) => toggleNlUse(e.target.checked)} /> {t("df.nlUse")}
        </label>
        {usedByWall.length > 0 && <p className="hint note">{t("df.nlUsedByWall", { sections: usedByWall.join(", ") })}</p>}
        {nlUse && (
          <>
            <label className="row">
              <span>{t("df.nlCurve")}</span>
              <select aria-label={t("df.nlCurve")} value={nlCurve} onChange={(e) => setNlCurve(e.target.value as CurveMode)}>
                <option value="mander" disabled={type !== "concrete"}>
                  {t("df.nlMander")}
                </option>
                <option value="bilinear" disabled={type !== "steel"}>
                  {t("df.nlBilinear")}
                </option>
                <option value="user">{t("df.nlUser")}</option>
              </select>
            </label>
            {nlCurve === "mander" && (
              <>
                <div className="row">
                  <span>{STRENGTH_SYMBOL.fc}</span>
                  <span className="nl-readonly">
                    {strengths.fc.trim() ? `${strengths.fc.trim()} ${U.label("stress")}` : "—"} {t("df.nlFromAbove")}
                  </span>
                </div>
                <NumberField label={t("df.nlStrainAtFc")} value={strainAtFc} onChange={setStrainAtFc} />
                <NumberField label={t("df.nlStrainAtUltimate")} value={strainAtUltimate} onChange={setStrainAtUltimate} />
                <NumberField label={t("df.nlFinalSlope")} value={finalSlope} onChange={setFinalSlope} />
              </>
            )}
            {nlCurve === "bilinear" && (
              <>
                <div className="row">
                  <span>{STRENGTH_SYMBOL.fy}</span>
                  <span className="nl-readonly">
                    {strengths.fy.trim() ? `${strengths.fy.trim()} ${U.label("stress")}` : "—"} {t("df.nlFromAbove")}
                  </span>
                </div>
                <div className="row">
                  <span>{STRENGTH_SYMBOL.fu}</span>
                  <span className="nl-readonly">
                    {strengths.fu.trim() ? `${strengths.fu.trim()} ${U.label("stress")}` : "—"} {t("df.nlFromAbove")}
                  </span>
                </div>
              </>
            )}
            <div className="row">
              <span>{t("df.nlPoints")}</span>
            </div>
            {nlCurve === "user" ? (
              <>
                <table className="nl-table" aria-label={t("df.nlPoints")}>
                  <thead>
                    <tr>
                      <th>{t("df.nlStrain")}</th>
                      <th>
                        {t("df.nlStress")} ({U.label("stress")})
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {userRows.map((row, i) => (
                      <tr key={i} className={selectedRow === i ? "selected" : undefined} onClick={() => setSelectedRow(i)}>
                        <td>
                          <input
                            aria-label={`${t("df.nlStrain")} ${i + 1}`}
                            value={row.e}
                            onFocus={() => setSelectedRow(i)}
                            onChange={(e) => setUserRows(userRows.map((r, j) => (j === i ? { ...r, e: e.target.value } : r)))}
                          />
                        </td>
                        <td>
                          <input
                            aria-label={`${t("df.nlStress")} ${i + 1}`}
                            value={row.s}
                            onFocus={() => setSelectedRow(i)}
                            onChange={(e) => setUserRows(userRows.map((r, j) => (j === i ? { ...r, s: e.target.value } : r)))}
                          />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                <div className="nl-table-buttons">
                  <button type="button" onClick={addUserRow}>
                    {t("df.nlAddRow")}
                  </button>
                  <button type="button" disabled={userRows.length <= 1} onClick={deleteUserRow}>
                    {t("df.nlDeleteRow")}
                  </button>
                </div>
              </>
            ) : (
              <>
                <table className="nl-table disabled" aria-label={t("df.nlPoints")}>
                  <thead>
                    <tr>
                      <th>{t("df.nlStrain")}</th>
                      <th>
                        {t("df.nlStress")} ({U.label("stress")})
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {(previewPoints ?? []).map(([ev, sv], i) => (
                      <tr key={i}>
                        <td>
                          <input disabled value={inputNumber(ev)} aria-label={`${t("df.nlStrain")} ${i + 1}`} />
                        </td>
                        <td>
                          <input disabled value={U.show(sv, "stress")} aria-label={`${t("df.nlStress")} ${i + 1}`} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                <div className="nl-table-buttons">
                  <button type="button" onClick={editAsUser}>
                    {t("df.nlEditAsUser")}
                  </button>
                </div>
              </>
            )}

            <label className="row">
              <span>{t("df.nlHysteresis")}</span>
              {type === "concrete" ? (
                <select aria-label={t("df.nlHysteresis")} value="concrete" disabled>
                  <option value="concrete">{t("df.nlHysConcrete")}</option>
                </select>
              ) : (
                <select aria-label={t("df.nlHysteresis")} value={nlHys} onChange={(e) => setNlHys(e.target.value as SteelHysteresis)}>
                  {STEEL_HYSTERESIS.map(([k, label]) => (
                    <option key={k} value={k}>
                      {t(label)}
                    </option>
                  ))}
                </select>
              )}
            </label>

            {type === "concrete" && <NumberField label={t("df.nlEnergy")} value={energyFactor} onChange={setEnergyFactor} />}

            {type !== "concrete" && nlHys === "pivot" && (
              <>
                <div className="nl-pivot-grid">
                  <NumberField label={t("df.nlAlpha1")} title={t("df.nlAlpha1Tip")} value={pivotTexts.alpha1} onChange={(x) => setPivotTexts({ ...pivotTexts, alpha1: x })} width={70} />
                  <NumberField label={t("df.nlAlpha2")} title={t("df.nlAlpha2Tip")} value={pivotTexts.alpha2} onChange={(x) => setPivotTexts({ ...pivotTexts, alpha2: x })} width={70} />
                  <NumberField label={t("df.nlBeta1")} title={t("df.nlBeta1Tip")} value={pivotTexts.beta1} onChange={(x) => setPivotTexts({ ...pivotTexts, beta1: x })} width={70} />
                  <NumberField label={t("df.nlBeta2")} title={t("df.nlBeta2Tip")} value={pivotTexts.beta2} onChange={(x) => setPivotTexts({ ...pivotTexts, beta2: x })} width={70} />
                </div>
                <NumberField label={"η"} value="0" onChange={() => {}} disabled width={70} />
                <p className="hint note">{t("df.nlEtaZero")}</p>
              </>
            )}

            <div className="row">
              <span>{t("df.nlLimits")}</span>
            </div>
            {limitStates.length > 0 ? (
              <table className="nl-table" aria-label={t("df.nlLimits")}>
                <thead>
                  <tr>
                    <th>{t("df.nlLimitState")}</th>
                    <th>{t("df.nlCompression")}</th>
                    <th>{t("df.nlTension")}</th>
                  </tr>
                </thead>
                <tbody>
                  {limitStates.map((ls) => (
                    <tr key={ls.id}>
                      <td>{ls.id}</td>
                      <td>
                        <input
                          aria-label={`${ls.id} ${t("df.nlCompression")}`}
                          value={limitTexts[ls.id]?.compression ?? ""}
                          onChange={(e) =>
                            setLimitTexts({
                              ...limitTexts,
                              [ls.id]: { compression: e.target.value, tension: limitTexts[ls.id]?.tension ?? "" },
                            })
                          }
                        />
                      </td>
                      <td>
                        <input
                          aria-label={`${ls.id} ${t("df.nlTension")}`}
                          value={limitTexts[ls.id]?.tension ?? ""}
                          onChange={(e) =>
                            setLimitTexts({
                              ...limitTexts,
                              [ls.id]: { compression: limitTexts[ls.id]?.compression ?? "", tension: e.target.value },
                            })
                          }
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : (
              <>
                <table className="nl-table disabled" aria-label={t("df.nlLimits")}>
                  <thead>
                    <tr>
                      <th>{t("df.nlLimitState")}</th>
                      <th>{t("df.nlCompression")}</th>
                      <th>{t("df.nlTension")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr>
                      <td>—</td>
                      <td>
                        <input disabled value="" />
                      </td>
                      <td>
                        <input disabled value="" />
                      </td>
                    </tr>
                  </tbody>
                </table>
                <p className="hint note">{t("df.nlNoLimitStates")}</p>
              </>
            )}
          </>
        )}
      </fieldset>

      {type === "concrete" && (
        <fieldset className="nl-group">
          <legend>{t("df.timeGroup")}</legend>
          <label className="check">
            <input
              type="checkbox"
              checked={timeState.enabled}
              onChange={(e) => setTimeState({ ...timeState, enabled: e.target.checked })}
            />{" "}
            {t("df.timeUse")}
          </label>
          {timeState.enabled && (
            <>
              <label className="row">
                <span>{t("df.timeCode")}</span>
                <select
                  aria-label={t("df.timeCode")}
                  value={timeState.code}
                  onChange={(e) => setTimeState({ ...timeState, code: e.target.value as TimeCode })}
                >
                  <option value="ceb-fip-90">{t("df.timeCode90")}</option>
                  <option value="ceb-fip-2010">{t("df.timeCode2010")}</option>
                </select>
              </label>
              <div className="radio-list horizontal">
                <label className="check">
                  <input
                    type="checkbox"
                    checked={timeState.aging}
                    onChange={(e) => setTimeState({ ...timeState, aging: e.target.checked })}
                  />{" "}
                  {t("df.timeAging")}
                </label>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={timeState.creep}
                    onChange={(e) => setTimeState({ ...timeState, creep: e.target.checked })}
                  />{" "}
                  {t("df.timeCreep")}
                </label>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={timeState.shrinkage}
                    onChange={(e) => setTimeState({ ...timeState, shrinkage: e.target.checked })}
                  />{" "}
                  {t("df.timeShrinkage")}
                </label>
              </div>
              <NumberField
                label={t("df.timeHumidity")}
                value={timeState.humidityPct}
                onChange={(x) => setTimeState({ ...timeState, humidityPct: x })}
                unit="%"
                width={80}
              />
              <NumberField
                label={t("df.timeShrinkageStart")}
                value={timeState.shrinkageStart}
                onChange={(x) => setTimeState({ ...timeState, shrinkageStart: x })}
                unit={t("df.timeDays")}
                width={80}
              />
              <NumberField
                label={t("df.timeCementS")}
                value={timeState.cementS}
                onChange={(x) => setTimeState({ ...timeState, cementS: x })}
                width={80}
              />
              {timeState.code === "ceb-fip-90" && (
                <NumberField
                  label={t("df.timeShrinkageCoeff")}
                  value={timeState.shrinkageCoeff}
                  onChange={(x) => setTimeState({ ...timeState, shrinkageCoeff: x })}
                  width={80}
                />
              )}
              <div className="row">
                <label className="row">
                  <span>{t("df.timePlot")}</span>
                  <select
                    aria-label={t("df.timePlot")}
                    value={timePlotKind}
                    onChange={(e) => setTimePlotKind(e.target.value as TimePlotKind)}
                  >
                    <option value="creep">{t("df.timePlot.creep")}</option>
                    <option value="shrinkage">{t("df.timePlot.shrinkage")}</option>
                    <option value="modulus">{t("df.timePlot.modulus")}</option>
                  </select>
                </label>
              </div>
              <div className="row">
                <NumberField
                  label={t("df.timePlotNotional")}
                  value={plotNotional}
                  onChange={setPlotNotional}
                  unit={U.label("sectionLength")}
                  width={70}
                />
                <NumberField
                  label={t("df.timePlotLoadAge")}
                  value={plotLoadAge}
                  onChange={setPlotLoadAge}
                  unit={t("df.timeDays")}
                  width={60}
                />
              </div>
              {(() => {
                const eVal = U.read(E, "modulus");
                const fcVal = strengths.fc.trim() ? U.read(strengths.fc, "stress") : null;
                const hM = U.read(plotNotional, "sectionLength");
                const t0Val = parseNumber(plotLoadAge);
                const preview = buildMaterialFromForm(
                  {
                    id: id || "PREVIEW",
                    type: "concrete",
                    E: eVal ?? 30e6,
                    mode: "nu",
                    v: 0.2,
                    weight: 0,
                    strengths: fcVal ? { fc: fcVal } : {},
                    time: timeState,
                  },
                  material,
                );
                if (!preview.ok || !preview.material.time || eVal === null || !(eVal > 0) || hM === null || !(hM > 0) || t0Val === null || !(t0Val > 0)) {
                  return null;
                }
                if ((timePlotKind === "creep" || timePlotKind === "shrinkage") && (fcVal === null || !(fcVal > 0))) {
                  return <p className="hint note">{t("df.timePlotNeedFc")}</p>;
                }
                const pts = sampleTimeCurve(
                  timePlotKind,
                  preview.material.time,
                  timePlotKind === "modulus" ? (parseNumber(U.show(eVal, "modulus")) ?? eVal) : eVal,
                  fcVal ?? 30e3,
                  hM * 1000,
                  t0Val,
                );
                const yUnit =
                  timePlotKind === "shrinkage"
                    ? "×10⁻⁶"
                    : timePlotKind === "modulus"
                      ? U.label("modulus")
                      : "";
                return <ConcreteTimePlot kind={timePlotKind} points={pts} yUnit={yUnit} />;
              })()}
            </>
          )}
          <p className="hint">{t("df.timeHint")}</p>
        </fieldset>
      )}

      <p className="hint">{t("df.materialHint")}</p>
      <p className="hint">{t("df.strengthHint")}</p>
      {type === "concrete" && <p className="hint">{t("df.frHint")}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {material ? t("dlg.apply") : t("dlg.add")}
        </button>
        {material && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </div>
  );
}


export function SectionsDialog() {
  const model = useStore((s) => s.model);
  const [selected, setSelected] = useState<string | null>(() => initialItem(model.sections));
  const current = model.sections.find((m) => m.id === selected);
  return (
    <Dialog title={t("df.frameSections")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("df.sectionsList")} items={model.sections.map((m) => m.id)} selected={selected} onSelect={setSelected} remove={deleteSection} />
        <SectionForm key={selected ?? "(new)"} section={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

const PROP_FIELDS: { key: keyof SectionProps; label: Key; q: Quantity }[] = [
  { key: "A", label: "df.propA", q: "sectionArea" },
  { key: "I33", label: "df.propI33", q: "length4" },
  { key: "I22", label: "df.propI22", q: "length4" },
  { key: "J", label: "df.propJ", q: "length4" },
  { key: "As2", label: "df.propAs2", q: "sectionArea" },
  { key: "As3", label: "df.propAs3", q: "sectionArea" },
];

type Plain = Exclude<ShapeKind, "aisc">;
type Mode = "general" | "nonprismatic" | ShapeKind;

/** A shape's outline drawn to scale (steel dark, a composite's concrete light), local 3 across, 2 up. */
export function ShapeDrawing({ props }: { props: ShapeProps }) {
  const size = 150;
  const all = [...props.outline, ...(props.fill_outline ?? [])].flat();
  if (!all.length) return null;
  const span = Math.max(props.width, props.depth) || 1;
  const k = (size - 16) / span;
  const path = (polys: [number, number][][]) =>
    polys.map((p) => p.map(([h, v], i) => `${i ? "L" : "M"}${(size / 2 + h * k).toFixed(2)},${(size / 2 - v * k).toFixed(2)}`).join(" ") + " Z").join(" ");
  const [c2, c3] = props.centroid_offset;
  return (
    <svg className="shape-drawing" width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={t("sh.drawing")}>
      {props.fill_outline?.length ? <path d={path(props.fill_outline)} className="shape-fill" fillRule="evenodd" /> : null}
      <path d={path(props.outline)} className="shape-steel" fillRule="evenodd" />
      <circle cx={size / 2 + c3 * k} cy={size / 2 - c2 * k} r={2.5} className="shape-centroid" />
    </svg>
  );
}

/** The numbers a shape gives, as a table (the solver's values). */
function ShapeTable({ props }: { props: ShapeProps }) {
  const U = useUnits();
  const rows: [string, number, Quantity][] = [
    [t("df.propA"), props.A, "sectionArea"],
    [t("df.propI33"), props.I33, "length4"],
    [t("df.propI22"), props.I22, "length4"],
    ...(props.I23 ? ([[t("sh.propI23"), props.I23, "length4"]] as [string, number, Quantity][]) : []),
    [t("df.propJ"), props.J, "length4"],
    [t("df.propAs2"), props.As2, "sectionArea"],
    [t("df.propAs3"), props.As3, "sectionArea"],
    ...(props.centroid_offset[0] || props.centroid_offset[1]
      ? ([
          [t("sh.centroid2"), props.centroid_offset[0], "sectionLength"],
          [t("sh.centroid3"), props.centroid_offset[1], "sectionLength"],
        ] as [string, number, Quantity][])
      : []),
    ...(props.self_weight ? ([[t("sh.selfWeight"), props.self_weight, "forcePerLength"]] as [string, number, Quantity][]) : []),
  ];
  return (
    <table className="props" data-testid="shape-props">
      <tbody>
        {rows.map(([label, v, q]) => (
          <tr key={label}>
            <td>{label}</td>
            <td>
              {U.fmt(v, q)} {U.label(q)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Parses Notional size and Bars for creep fields from SectionForm (exported for unit tests). */
export function readSectionTimeFields(
  notionalText: string,
  areaText: string,
  eText: string,
  U: Pick<ReturnType<typeof useUnits>, "read">,
  sectionArea?: number,
): { ok: true; notional_size: number | undefined; reinforcement: SectionReinforcement | undefined } | { ok: false; error: string } {
  let notional_size: number | undefined;
  if (notionalText.trim() !== "") {
    const h = U.read(notionalText, "sectionLength");
    if (h === null || !(h > 0)) return { ok: false, error: t("df.notionalSizeErr") };
    notional_size = h;
  }
  const reinf: SectionReinforcement = {};
  if (areaText.trim() !== "") {
    const a = U.read(areaText, "sectionArea");
    if (a === null || a < 0 || (sectionArea !== undefined && sectionArea > 0 && a >= sectionArea)) {
      return { ok: false, error: t("df.creepBarsAreaErr") };
    }
    reinf.area = a;
  }
  if (eText.trim() !== "") {
    const eVal = U.read(eText, "modulus");
    if (eVal === null || !(eVal > 0)) return { ok: false, error: t("df.creepBarsEErr") };
    reinf.E = eVal;
  }
  return { ok: true, notional_size, reinforcement: Object.keys(reinf).length > 0 ? reinf : undefined };
}

function SectionForm({ section, onSaved }: { section?: Section; onSaved(id: string | null): void }) {
  const U = useUnits();
  const model = useStore((s) => s.model);
  const [id, setId] = useState(section?.id ?? "");
  const initialShape = section ? sectionShape(model, section) : defaultShape("rectangle");
  const [mode, setMode] = useState<Mode>(section?.nonprismatic ? "nonprismatic" : (initialShape?.type ?? "general"));
  // A nonprismatic section's segments, as typed; they refer to other, ordinary sections.
  const eligible = segmentSections(model, section?.id);
  const [segments, setSegments] = useState(() => segmentRows(section, eligible, U));
  // Lengths as typed (display units), by key; the core of an encased section under "core.".
  const show = (v: number | undefined) => (v === undefined ? "" : U.show(v, "sectionLength"));
  const textsOf = (s: ShapeSpec): Record<string, string> => {
    const out: Record<string, string> = {};
    for (const k of LENGTHS) out[k] = show(s[k]);
    for (const k of CORE_LENGTHS) out[`core.${k}`] = show(s.core?.[k]);
    return out;
  };
  const [texts, setTexts] = useState<Record<string, string>>(() => textsOf(initialShape?.type === "aisc" || !initialShape ? defaultShape("rectangle") : initialShape));
  // The steel list: its shapes (loaded once), the type shown, a search and the chosen name.
  const [list, setList] = useState<[string, string][] | null>(null);
  const [listType, setListType] = useState(() => (initialShape?.type === "aisc" ? (initialShape.name ?? "").replace(/[0-9].*$/, "") || "W" : "W"));
  const [search, setSearch] = useState("");
  const [listName, setListName] = useState(initialShape?.type === "aisc" ? (initialShape.name ?? "") : "");
  useEffect(() => {
    if (mode !== "aisc" || list) return;
    backend.sectionList().then(setList, (e) => setError(errorText(e)));
  }, [mode, list]);
  const [stiffZone, setStiffZone] = useState(section?.stiff_zone ?? false);
  // Beam bars for cracked load cases (rectangles): depths of the bar centres and areas, as typed.
  const [beamBars, setBeamBars] = useState(() => {
    const b = section?.beam_bars;
    return {
      on: !!b,
      ct: b ? U.show(b.cover_top, "sectionLength") : "",
      cb: b ? U.show(b.cover_bottom, "sectionLength") : "",
      top: b?.top ? U.show(b.top, "sectionArea") : "",
      bottom: b?.bottom ? U.show(b.bottom, "sectionArea") : "",
    };
  });
  /** The beam bars as typed (a rectangle only), or null when a number is missing. */
  const readBars = (): { beam_bars?: BeamBars } | null => {
    if (mode !== "rectangle" || !beamBars.on) return {};
    const [ct, cb] = [U.read(beamBars.ct, "sectionLength"), U.read(beamBars.cb, "sectionLength")];
    const [top, bottom] = [U.read(beamBars.top, "sectionArea", true), U.read(beamBars.bottom, "sectionArea", true)];
    if (ct === null || cb === null || top === null || bottom === null) return null;
    return { beam_bars: { cover_top: ct, cover_bottom: cb, ...(top > 0 ? { top } : {}), ...(bottom > 0 ? { bottom } : {}) } };
  };
  const [flags, setFlags] = useState<Record<FlagKey, boolean>>(() => ({
    mirror: !!initialShape?.mirror,
    mirror2: !!initialShape?.mirror2,
    mirror3: !!initialShape?.mirror3,
  }));
  const steelDefault = model.materials.find((m) => /steel|a992|stl/i.test(m.id))?.id ?? model.materials[0]?.id ?? "";
  const concreteDefault = model.materials.find((m) => /con|fc/i.test(m.id))?.id ?? model.materials[0]?.id ?? "";
  const [steel, setSteel] = useState(initialShape?.material ?? steelDefault);
  const [fill, setFill] = useState(initialShape?.fill ?? initialShape?.encasement ?? concreteDefault);
  const [props, setProps] = useState<Record<keyof SectionProps, string>>({
    A: U.show(section?.A, "sectionArea"),
    I33: U.show(section?.I33, "length4"),
    I22: U.show(section?.I22, "length4"),
    J: U.show(section?.J, "length4"),
    As2: U.show(section?.As2 ?? 0, "sectionArea"),
    As3: U.show(section?.As3 ?? 0, "sectionArea"),
  });
  // A general section's depth and width (for automatic end offsets; blank = none).
  const [size, setSize] = useState({ d: section?.depth ? U.show(section.depth, "sectionLength") : "", b: section?.width ? U.show(section.width, "sectionLength") : "" });
  const [notionalSize, setNotionalSize] = useState(() => (section?.notional_size !== undefined ? U.show(section.notional_size, "sectionLength") : ""));
  const [creepBarsArea, setCreepBarsArea] = useState(() => (section?.reinforcement?.area !== undefined ? U.show(section.reinforcement.area, "sectionArea") : ""));
  const [creepBarsE, setCreepBarsE] = useState(() => (section?.reinforcement?.E !== undefined ? U.show(section.reinforcement.E, "modulus") : ""));
  const [mods, setMods] = useState(() => modifierTexts(FRAME_MODIFIERS, section?.modifiers));
  const [error, setError] = useState("");
  const [computed, setComputed] = useState<{ key: string; props?: ShapeProps; error?: string } | null>(null);
  // A save waiting for the solver's numbers still adds the section after the form is left (Add New…),
  // but no longer selects it.
  const alive = useRef(true);
  useEffect(
    () => () => {
      alive.current = false;
    },
    [],
  );

  /** The shape as typed, or a message saying what is missing. */
  const spec = (): ShapeSpec | string => {
    if (mode === "general" || mode === "nonprismatic") return "";
    if (mode === "aisc") return listName ? { type: "aisc", name: listName } : t("sh.pickList");
    const info = SHAPES[mode];
    const s: ShapeSpec = { type: mode };
    for (const [k] of info.lengths) {
      const blank = texts[k].trim() === "";
      if (blank && OPTIONAL_LENGTHS.includes(k)) continue;
      const v = U.read(texts[k], "sectionLength");
      if (v === null || !(v > 0 || (k === "gap" && v === 0))) return t("df.dimsPositive");
      s[k] = v;
    }
    for (const [k] of info.flags) if (flags[k]) s[k] = true;
    if (info.fill) {
      s.material = steel;
      s[info.fill] = fill;
    }
    if (mode === "encased_rectangle" || mode === "encased_circle") {
      const core: ShapeSpec = { type: "i" };
      for (const k of CORE_LENGTHS) {
        const v = U.read(texts[`core.${k}`], "sectionLength");
        if (v === null || !(v > 0)) return t("df.dimsPositive");
        core[k] = v;
      }
      s.core = core;
    }
    return s;
  };
  const current = spec();
  const key = typeof current === "string" ? current : JSON.stringify(current);
  const materials = model.materials;
  useEffect(() => {
    if (typeof current === "string") return;
    let stale = false;
    const timer = setTimeout(() => {
      backend.section(current, materials, model.units?.length).then(
        (p) => !stale && setComputed({ key, props: p }),
        (e) => !stale && setComputed({ key, error: errorText(e) }),
      );
    }, 150);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, materials]);
  const shown = computed?.key === key ? computed : null;

  const save = async () => {
    const modifiers = readModifierTexts(FRAME_MODIFIERS, mods, false);
    if (!modifiers && mode !== "nonprismatic") return setError(t("mod.enterNumbers"));
    if (mode === "nonprismatic") {
      const segs = readSegments(segments, U);
      if (!segs) return setError(t("df.allNumbers"));
      const sec: Section = { id: id.trim(), A: 0, I22: 0, I33: 0, J: 0, nonprismatic: { segments: segs } };
      if (useStore.getState().edit((m) => upsertSection(m, section?.id ?? null, sec))) {
        setError("");
        onSaved(sec.id);
      }
      return;
    }
    if (mode === "general") {
      const v = Object.fromEntries(PROP_FIELDS.map((f) => [f.key, U.read(props[f.key], f.q, f.key.startsWith("As"))]));
      if (Object.values(v).some((x) => x === null)) return setError(t("df.allNumbers"));
      const timeF = readSectionTimeFields(notionalSize, creepBarsArea, creepBarsE, U, v.A as number);
      if (!timeF.ok) return setError(timeF.error);
      const sec: Section = {
        id: id.trim(),
        ...(v as unknown as SectionProps),
        // Not shown for a section given by numbers, so they stay.
        ...(section && !initialShape ? { I23: section.I23, beam_bars: section.beam_bars } : {}),
        modifiers: modifiers as FrameModifiers,
        ...(stiffZone ? { stiff_zone: true } : {}),
        notional_size: timeF.notional_size,
        reinforcement: timeF.reinforcement,
      };
      const [d, b] = [U.read(size.d, "sectionLength", true), U.read(size.b, "sectionLength", true)];
      if (d === null || b === null) return setError(t("df.allNumbers"));
      if (d > 0) sec.depth = d;
      if (b > 0) sec.width = b;
      if (useStore.getState().edit((m) => upsertSection(m, section?.id ?? null, sec, null))) {
        setError("");
        onSaved(sec.id);
      }
      return;
    }
    if (typeof current === "string") return setError(current);
    const bars = readBars();
    if (!bars) return setError(t("df.allNumbers"));
    let p: ShapeProps;
    try {
      p = shown?.props ?? (await backend.section(current, materials, model.units?.length));
    } catch (e) {
      return alive.current ? setError(errorText(e)) : undefined;
    }
    const timeF = readSectionTimeFields(notionalSize, creepBarsArea, creepBarsE, U, p.A);
    if (!timeF.ok) return setError(timeF.error);
    const sec: Section = {
      id: id.trim(),
      A: p.A,
      I22: p.I22,
      I33: p.I33,
      J: p.J,
      As2: p.As2,
      As3: p.As3,
      depth: p.depth,
      width: p.width,
      modifiers: modifiers as FrameModifiers,
      ...(p.I23 ? { I23: p.I23 } : {}),
      centroid_offset: p.centroid_offset,
      ...(p.self_weight ? { self_weight: p.self_weight } : {}),
      ...(stiffZone ? { stiff_zone: true } : {}),
      notional_size: timeF.notional_size,
      reinforcement: timeF.reinforcement,
      ...bars,
    };
    const keep: ShapeSpec = current.type === "aisc" && p.like ? { ...current, like: p.like } : current;
    if (useStore.getState().edit((m) => upsertSection(m, section?.id ?? null, sec, keep)) && alive.current) {
      setError("");
      onSaved(sec.id);
    }
  };
  const remove = () => {
    if (section && useStore.getState().edit((m) => deleteSection(m, section.id))) onSaved(null);
  };
  const changeMode = (m: Mode) => {
    setMode(m);
    if (m !== "general" && m !== "aisc" && m !== "nonprismatic") setTexts(textsOf(defaultShape(m)));
  };
  const length = (k: string, label: string) => (
    <NumberField key={k} label={label} value={texts[k] ?? ""} onChange={(v) => setTexts({ ...texts, [k]: v })} unit={U.label("sectionLength")} width={90} />
  );
  const materialSelect = (label: string, value: string, onChange: (v: string) => void) => (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}>
        {model.materials.map((m) => (
          <option key={m.id} value={m.id}>
            {m.id}
          </option>
        ))}
      </select>
    </label>
  );
  const info = mode === "general" || mode === "aisc" || mode === "nonprismatic" ? null : SHAPES[mode];
  const types = list ? [...new Set(list.map(([, k]) => k))] : [];
  const needle = search.trim().toUpperCase();
  const names = (list ?? []).filter(([n, k]) => (needle ? n.toUpperCase().includes(needle) : k === listType)).map(([n]) => n);
  const result =
    typeof current === "string" ? (
      <p className="error">{current}</p>
    ) : shown?.error ? (
      <p className="error">{shown.error}</p>
    ) : shown?.props ? (
      <div className="shape-result">
        <ShapeDrawing props={shown.props} />
        <ShapeTable props={shown.props} />
      </div>
    ) : (
      <p className="hint note">{t("sh.working")}</p>
    );
  return (
    <div className="define-form">
      <h4>{section ? t("df.section", { id: section.id }) : t("df.newSection")}</h4>
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("df.shape")}</span>
        <select aria-label={t("df.sectionShape")} value={mode} onChange={(e) => changeMode(e.target.value as Mode)}>
          <option value="general">{t("df.shapeGeneral")}</option>
          <option value="aisc">{t("sh.aisc")}</option>
          {(Object.keys(SHAPES) as Plain[]).map((k) => (
            <option key={k} value={k}>
              {t(SHAPES[k].label)}
            </option>
          ))}
          <option value="nonprismatic">{t("df.shapeNonprismatic")}</option>
        </select>
      </label>
      {mode === "nonprismatic" ? (
        <NonprismaticFields rows={segments} onChange={setSegments} eligible={eligible} U={U} />
      ) : mode === "aisc" ? (
        <>
          {!list ? (
            <p className="hint note">{t("sh.working")}</p>
          ) : (
            <div className="list-pick">
              <label className="row">
                <span>{t("sh.listType")}</span>
                <select aria-label={t("sh.listType")} value={listType} onChange={(e) => setListType(e.target.value)}>
                  {types.map((k) => (
                    <option key={k} value={k}>
                      {k}
                    </option>
                  ))}
                </select>
              </label>
              <NumberField label={t("sh.listSearch")} value={search} onChange={setSearch} width={140} />
              <select size={8} aria-label={t("sh.listName")} value={listName} onChange={(e) => setListName(e.target.value)}>
                {names.map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </select>
            </div>
          )}
          <p className="hint">{t("sh.aiscHint")}</p>
          {listName && result}
        </>
      ) : info ? (
        <>
          <div className="field-grid">{info.lengths.map(([k, label]) => length(k, t(label)))}</div>
          {info.lengths.some(([k]) => OPTIONAL_LENGTHS.includes(k)) && <p className="hint">{t("sh.optional")}</p>}
          {(mode === "encased_rectangle" || mode === "encased_circle") && (
            <>
              <p className="hint note">{t("sh.core")}</p>
              <div className="field-grid">{CORE_LENGTHS.map((k) => length(`core.${k}`, t(CORE_LABELS[k])))}</div>
            </>
          )}
          {info.flags.map(([k, label]) => (
            <label key={k} className="check">
              <input type="checkbox" checked={flags[k]} onChange={(e) => setFlags({ ...flags, [k]: e.target.checked })} /> {t(label)}
            </label>
          ))}
          {info.fill && (
            <>
              {materialSelect(t("sh.steelMaterial"), steel, setSteel)}
              {materialSelect(t(info.fill === "fill" ? "sh.fillMaterial" : "sh.encasementMaterial"), fill, setFill)}
              <p className="hint">{t("sh.compositeHint")}</p>
            </>
          )}
          {typeof current === "string" ? (
            <p className="error">{current}</p>
          ) : shown?.error ? (
            <p className="error">{shown.error}</p>
          ) : shown?.props ? (
            <div className="shape-result">
              <ShapeDrawing props={shown.props} />
              <ShapeTable props={shown.props} />
            </div>
          ) : (
            <p className="hint note">{t("sh.working")}</p>
          )}
        </>
      ) : (
        <div className="field-grid">
          <NumberField label={t("df.depth2")} value={size.d} onChange={(v) => setSize({ ...size, d: v })} unit={U.label("sectionLength")} width={110} />
          <NumberField label={t("df.width3")} value={size.b} onChange={(v) => setSize({ ...size, b: v })} unit={U.label("sectionLength")} width={110} />
          {PROP_FIELDS.map((f) => (
            <NumberField
              key={f.key}
              label={t(f.label)}
              value={props[f.key]}
              onChange={(v) => setProps({ ...props, [f.key]: v })}
              unit={U.label(f.q)}
              width={110}
            />
          ))}
        </div>
      )}
      {mode !== "nonprismatic" && (
        <>
          <label className="check">
            <input type="checkbox" checked={stiffZone} onChange={(e) => setStiffZone(e.target.checked)} /> {t("df.stiffZone")}
          </label>
          <p className="hint">{t("df.stiffZoneHint")}</p>
        </>
      )}
      {mode === "rectangle" && (
        <>
          <label className="check">
            <input type="checkbox" checked={beamBars.on} onChange={(e) => setBeamBars({ ...beamBars, on: e.target.checked })} /> {t("df.beamBars")}
          </label>
          <div className="field-grid">
            <NumberField label={t("df.beamCoverTop")} value={beamBars.ct} onChange={(v) => setBeamBars({ ...beamBars, ct: v })} unit={U.label("sectionLength")} width={90} disabled={!beamBars.on} />
            <NumberField label={t("df.beamCoverBottom")} value={beamBars.cb} onChange={(v) => setBeamBars({ ...beamBars, cb: v })} unit={U.label("sectionLength")} width={90} disabled={!beamBars.on} />
            <NumberField label={t("df.beamTop")} value={beamBars.top} onChange={(v) => setBeamBars({ ...beamBars, top: v })} unit={U.label("sectionArea")} width={90} disabled={!beamBars.on} />
            <NumberField label={t("df.beamBottom")} value={beamBars.bottom} onChange={(v) => setBeamBars({ ...beamBars, bottom: v })} unit={U.label("sectionArea")} width={90} disabled={!beamBars.on} />
          </div>
          <p className="hint">{t("df.beamBarsHint")}</p>
        </>
      )}
      {mode !== "nonprismatic" && (
        <>
          {(() => {
            let autoNotional = "";
            if (mode === "rectangle") {
              const d = U.read(texts.depth ?? "", "sectionLength");
              const w = U.read(texts.width ?? "", "sectionLength");
              if (d !== null && w !== null && d > 0 && w > 0) autoNotional = U.show((d * w) / (d + w), "sectionLength");
            } else if (mode === "circle") {
              const d = U.read(texts.diameter ?? "", "sectionLength");
              if (d !== null && d > 0) autoNotional = U.show(d / 2, "sectionLength");
            }
            return (
              <div className="field-grid">
                <NumberField
                  label={t("df.notionalSize")}
                  value={notionalSize}
                  onChange={setNotionalSize}
                  unit={U.label("sectionLength")}
                  placeholder={autoNotional}
                  width={90}
                />
                <NumberField
                  label={t("df.creepBarsArea")}
                  value={creepBarsArea}
                  onChange={setCreepBarsArea}
                  unit={U.label("sectionArea")}
                  width={90}
                />
                <NumberField
                  label={t("df.creepBarsE")}
                  value={creepBarsE}
                  onChange={setCreepBarsE}
                  unit={U.label("modulus")}
                  placeholder={U.show(DEFAULT_BAR_E, "modulus")}
                  width={90}
                />
              </div>
            );
          })()}
          <p className="hint">{t("df.creepBarsHint")}</p>
        </>
      )}
      {mode !== "nonprismatic" && <SectionModifiers names={FRAME_MODIFIERS} values={mods} onChange={setMods} />}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={() => void save()}>
          {section ? t("dlg.apply") : t("dlg.add")}
        </button>
        {section && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </div>
  );
}

const LENGTHS: LengthKey[] = ["depth", "width", "flange", "web", "bottom_width", "bottom_flange", "gap", "web_tip", "diameter", "wall"];
const CORE_LENGTHS: ("depth" | "width" | "flange" | "web")[] = ["depth", "width", "flange", "web"];
const CORE_LABELS: Record<(typeof CORE_LENGTHS)[number], Key> = {
  depth: "sh.coreDepth",
  width: "sh.coreWidth",
  flange: "sh.coreFlange",
  web: "sh.coreWeb",
};

