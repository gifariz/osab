// Define > Hinges, Assign > Frame > Frame Hinges, Assign > Area > Area Hinges, and Hinge Details
//.

import { useEffect, useState } from "react";

import { runCommand } from "../../commands/registry";
import { t, tn, type Key } from "../../i18n";
import { useGeneratedHinges } from "../../ipc/hingeLibraryCache";
import {
  HINGE_DIRS,
  defaultHingePoints,
  hingeDeformQuantity,
  hingeForceQuantity,
  hingePreviewCurve,
  hingeSideMagnitudes,
  hingeTypeOf,
  isHingeRelDeform,
  isHingeRelForce,
  isMomentHinge,
  validateHingeSide,
  yieldDeformOf,
  yieldForceOf,
} from "../../model/hingeLaws";
import {
  effectiveHingeKind,
  findHingeEntry,
  isCapacityEntry,
  isSingleKind,
  isWallAction,
  objectsUsingHinge,
  refusalFromReply,
  viewModelWithLibrary,
  type MigratedWalls,
} from "../../model/hingeLibrary";
import type {
  AreaHinge,
  FrameHinge,
  HingeBehaviour,
  HingeDirection,
  HingeProperty,
  HingeYield,
  Hysteresis,
  Id,
  WallHingeAt,
} from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { useUnits } from "../../units/useUnits";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { PlotPanel } from "../plot/PlotPanel";
import { initialItem } from "./DefineDialogs";
import { CapacityDefForm, CapacityListImportForm, FiberFrameDefForm, FiberWallDefForm, GeneratedHingeView, HingeRuleForm } from "./HingeLibraryForms";

export { HingeInspectDialog } from "./HingeLibraryForms";

const close = () => useStore.getState().openDialog(null);

const POINT_LABELS = ["B", "C", "D", "E"] as const;

const HYSTERESIS_OPTIONS: [Hysteresis, Key][] = [
  ["kinematic", "df.nlHysKinematic"],
  ["isotropic", "df.nlHysIsotropic"],
  ["takeda", "df.nlHysTakeda"],
  ["pivot", "df.nlHysPivot"],
];

interface PointRow {
  d: string;
  f: string;
}

function padSide(pts: [number, number][] | undefined): [number, number][] {
  const src = pts && pts.length >= 2 ? pts : defaultHingePoints();
  const out: [number, number][] = src.slice(0, 4).map(([d, f]) => [d, f]);
  while (out.length < 4) {
    const last = out[out.length - 1] ?? [0.02, 0.2];
    out.push([last[0] + 0.01, last[1]]);
  }
  return out;
}

type SelectionKey =
  | { kind: "def"; id: Id | null }
  | { kind: "rule"; id: Id | null }
  | { kind: "gen"; name: string }
  | { kind: "import" };

function encodeKey(k: SelectionKey): string {
  if (k.kind === "def") return k.id ? `def:${k.id}` : "def:";
  if (k.kind === "rule") return k.id ? `rule:${k.id}` : "rule:";
  if (k.kind === "import") return "";
  return `gen:${k.name}`;
}

function decodeKey(v: string): SelectionKey {
  if (v.startsWith("rule:")) return { kind: "rule", id: v.slice(5) || null };
  if (v.startsWith("gen:")) return { kind: "gen", name: v.slice(4) };
  return { kind: "def", id: v.startsWith("def:") ? v.slice(4) || null : v || null };
}

export function HingePropertiesDialog() {
  const model = useStore((s) => s.model);
  const hingeLib = useGeneratedHinges(model);
  const viewModel = viewModelWithLibrary(model, hingeLib);
  const defs = viewModel.hinge_properties ?? [];
  const rules = viewModel.hinge_rules ?? [];
  const gens = hingeLib.generated;

  const [sel, setSel] = useState<SelectionKey>(() => {
    const initDef = initialItem(defs);
    if (initDef) return { kind: "def", id: initDef };
    if (rules.length) return { kind: "rule", id: rules[0].id };
    return { kind: "def", id: null };
  });

  const currentDef = sel.kind === "def" && sel.id ? defs.find((p) => p.id === sel.id) : undefined;
  const currentRule = sel.kind === "rule" && sel.id ? rules.find((r) => r.id === sel.id) : undefined;
  const currentGen = sel.kind === "gen" ? gens.find((g) => g.name === sel.name) : undefined;

  const usage = (() => {
    if (sel.kind === "def" && sel.id) return objectsUsingHinge(viewModel, sel.id);
    if (sel.kind === "rule" && sel.id) return objectsUsingHinge(viewModel, sel.id);
    if (sel.kind === "gen" && currentGen) return { frames: [] as Id[], areas: currentGen.objects, areaSections: [] as Id[] };
    return { frames: [] as Id[], areas: [] as Id[], areaSections: [] as Id[] };
  })();
  const usageCount = usage.frames.length + usage.areas.length;

  const selectObjects = () => {
    if (!usageCount) return;
    useStore.getState().select(
      [
        ...usage.frames.map((id) => ({ kind: "frame" as const, id })),
        ...usage.areas.map((id) => ({ kind: "area" as const, id })),
      ],
      "replace",
    );
  };

  const selectValue =
    sel.kind === "import" || (sel.kind === "def" && sel.id === null) || (sel.kind === "rule" && sel.id === null)
      ? ""
      : encodeKey(sel);

  return (
    <Dialog title={t("df.hpTitle")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      {hingeLib.loadError && (
        <p className="err" role="alert" data-testid="hinge-library-error">
          {t("df.hlLoadError", { msg: hingeLib.loadError })}
        </p>
      )}
      <div className="define-layout">
        <div className="list-picker">
          <select
            size={10}
            aria-label={t("df.hpList")}
            value={selectValue}
            onChange={(e) => setSel(decodeKey(e.target.value))}
          >
            <optgroup label={t("df.hlDefsGroup")}>
              {defs.map((p) => {
                const err = refusalFromReply(hingeLib, p.id);
                return (
                  <option key={p.id} value={`def:${p.id}`}>
                    {err ? `⚠ ${p.id}` : p.id}
                  </option>
                );
              })}
            </optgroup>
            {rules.length > 0 && (
              <optgroup label={t("df.hlRulesGroup")}>
                {rules.map((r) => {
                  const err = refusalFromReply(hingeLib, r.id);
                  return (
                    <option key={r.id} value={`rule:${r.id}`}>
                      {err ? `⚠ ${r.id}` : r.id}
                    </option>
                  );
                })}
              </optgroup>
            )}
            {gens.length > 0 && (
              <optgroup label={t("df.hlGenGroup")}>
                {gens.map((g) => (
                  <option
                    key={g.name}
                    value={`gen:${g.name}`}
                    style={{ color: "#777", fontStyle: "italic" }}
                  >
                    🔒 {g.name} ({g.objects.length})
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          <button onClick={() => setSel({ kind: "def", id: null })}>{t("dlg.addNew")}</button>
          <button onClick={() => setSel({ kind: "rule", id: null })}>{t("df.hlAddRule")}</button>
          <button onClick={() => setSel({ kind: "import" })}>{t("df.hlImportCap")}</button>
          <button disabled={usageCount === 0} onClick={selectObjects}>
            {t("df.hlSelectObjects", { n: usageCount })}
          </button>
        </div>

        {sel.kind === "import" ? (
          <CapacityListImportForm migrated={hingeLib.migrated} />
        ) : sel.kind === "gen" && currentGen ? (
          <GeneratedHingeView
            key={currentGen.name}
            gen={currentGen}
            migrated={hingeLib.migrated}
            onSelectObjects={selectObjects}
            onCopied={(newId) => setSel({ kind: "def", id: newId })}
          />
        ) : sel.kind === "rule" ? (
          <HingeRuleForm
            key={sel.id ?? "(new-rule)"}
            rule={currentRule}
            refusal={currentRule ? refusalFromReply(hingeLib, currentRule.id) : undefined}
            migrated={hingeLib.migrated}
            onSaved={(id) => setSel({ kind: "rule", id })}
          />
        ) : (
          <HingeDefinitionContainer
            key={sel.kind === "def" ? (sel.id ?? "(new-def)") : "(new-def)"}
            prop={currentDef}
            refusal={currentDef ? refusalFromReply(hingeLib, currentDef.id) : undefined}
            migrated={hingeLib.migrated}
            onSaved={(id) => setSel({ kind: "def", id })}
          />
        )}
      </div>
    </Dialog>
  );
}

function HingeDefinitionContainer({
  prop,
  refusal,
  migrated,
  onSaved,
}: {
  prop?: HingeProperty;
  refusal?: string;
  migrated?: MigratedWalls;
  onSaved(id: Id | null): void;
}) {
  const effKind = prop ? effectiveHingeKind(prop) : "single";
  const initKind: "single" | "fiber-wall" | "fiber-frame" =
    effKind === "fiber-wall" ? "fiber-wall" : effKind === "fiber-frame" ? "fiber-frame" : "single";
  const initBeh: HingeBehaviour = prop?.behaviour === "capacity" ? "capacity" : "backbone";
  const [kind, setKind] = useState<"single" | "fiber-wall" | "fiber-frame">(initKind);
  const [behaviour, setBehaviour] = useState<HingeBehaviour>(initBeh);

  const changeKind = (next: "single" | "fiber-wall" | "fiber-frame") => {
    setKind(next);
    if (next !== "single") setBehaviour("backbone");
  };

  return (
    <div className="define-form">
      <h4>{prop ? t("df.hpOne", { id: prop.id }) : t("df.hpNew")}</h4>
      <label className="row">
        <span>{t("df.hlKind")}</span>
        <select aria-label={t("df.hlKind")} value={kind} onChange={(e) => changeKind(e.target.value as "single" | "fiber-wall" | "fiber-frame")}>
          <option value="single">{t("df.hlKindSingle")}</option>
          <option value="fiber-wall">{t("df.hlKindFiberWall")}</option>
          <option value="fiber-frame">{t("df.hlKindFiberFrame")}</option>
        </select>
      </label>
      <label className="row">
        <span>{t("df.hlBehaviour")}</span>
        <select
          aria-label={t("df.hlBehaviour")}
          value={behaviour}
          disabled={kind !== "single"}
          onChange={(e) => setBehaviour(e.target.value as HingeBehaviour)}
        >
          <option value="backbone">{t("df.hlBehBackbone")}</option>
          <option value="capacity">{t("df.hlBehCapacity")}</option>
        </select>
      </label>

      {kind === "fiber-frame" ? (
        <FiberFrameDefForm prop={prop} refusal={refusal} onSaved={onSaved} />
      ) : kind === "fiber-wall" ? (
        <FiberWallDefForm prop={prop} refusal={refusal} migrated={migrated} onSaved={onSaved} />
      ) : behaviour === "capacity" ? (
        <CapacityDefForm prop={prop} onSaved={onSaved} />
      ) : (
        <SingleBackboneForm prop={prop} onSaved={onSaved} />
      )}
    </div>
  );
}

function SingleBackboneForm({ prop, onSaved }: { prop?: HingeProperty; onSaved(id: string | null): void }) {
  const U = useUnits();
  const model = useStore((s) => s.model);
  const limitStates = model.limit_states ?? [];

  const initDir: HingeDirection = prop?.direction ?? "M3";
  const initRelF = prop ? isHingeRelForce(prop) : true;
  const initRelD = prop ? isHingeRelDeform(prop) : false;

  const showD = (v: number, dir: HingeDirection, rel: boolean) => (rel ? inputNumber(v) : U.show(v, hingeDeformQuantity(dir)));
  const showF = (v: number, dir: HingeDirection, rel: boolean) => (rel ? inputNumber(v) : U.show(v, hingeForceQuantity(dir)));

  const rowsOf = (pts: [number, number][] | undefined, dir: HingeDirection, relD: boolean, relF: boolean): PointRow[] =>
    padSide(pts).map(([d, f], i) => ({
      d: i === 0 ? "" : showD(d, dir, relD),
      f: showF(f, dir, relF),
    }));

  const [id, setId] = useState(prop?.id ?? "");
  const [direction, setDirection] = useState<HingeDirection>(initDir);
  const [relForce, setRelForce] = useState(initRelF);
  const [relDeform, setRelDeform] = useState(initRelD);
  const [yieldForce, setYieldForce] = useState(() => {
    const v = yieldForceOf(prop?.yield);
    return v !== undefined ? U.show(v, hingeForceQuantity(initDir)) : "";
  });
  const [yieldDeform, setYieldDeform] = useState(() => {
    const v = yieldDeformOf(prop?.yield);
    return v !== undefined ? U.show(v, hingeDeformQuantity(initDir)) : "";
  });
  const [posRows, setPosRows] = useState<PointRow[]>(() => rowsOf(prop?.points, initDir, initRelD, initRelF));
  const [symmetric, setSymmetric] = useState(() => !prop?.negative);
  const [negRows, setNegRows] = useState<PointRow[]>(() =>
    rowsOf(prop?.negative ? hingeSideMagnitudes(prop.negative) : prop?.points, initDir, initRelD, initRelF),
  );
  const [beyond, setBeyond] = useState<"extrapolate" | "zero">(prop?.beyond_last === "zero" ? "zero" : "extrapolate");
  const [hysteresis, setHysteresis] = useState<Hysteresis>(() => {
    const h = prop?.hysteresis;
    return h === "isotropic" || h === "takeda" || h === "pivot" ? h : "kinematic";
  });
  const [pivotTexts, setPivotTexts] = useState(() => ({
    alpha1: inputNumber(prop?.pivot?.alpha1 ?? 10),
    alpha2: inputNumber(prop?.pivot?.alpha2 ?? 10),
    beta1: inputNumber(prop?.pivot?.beta1 ?? 0.5),
    beta2: inputNumber(prop?.pivot?.beta2 ?? 0.5),
  }));
  const [negLimitRatio, setNegLimitRatio] = useState(() =>
    prop?.negative_limit ? inputNumber(prop.negative_limit.ratio) : "",
  );
  const [negLimitRelLen, setNegLimitRelLen] = useState(() =>
    prop?.negative_limit?.relative_length !== undefined ? inputNumber(prop.negative_limit.relative_length) : "",
  );
  const [dirty, setDirty] = useState(false);
  const [limitTexts, setLimitTexts] = useState<Record<string, string>>(() => {
    const out: Record<string, string> = {};
    for (const ls of limitStates) {
      const v = prop?.limits?.[ls.id];
      out[ls.id] = v !== undefined ? showD(v, initDir, initRelD) : "";
    }
    return out;
  });
  const [error, setError] = useState("");

  const dq = hingeDeformQuantity(direction);
  const fq = hingeForceQuantity(direction);
  const isMom = isMomentHinge(direction);

  const readSide = (rows: PointRow[]): [number, number][] | null => {
    const out: [number, number][] = [];
    for (let i = 0; i < rows.length; i++) {
      const dv = i === 0 ? 0 : relDeform ? parseNumber(rows[i].d) : U.read(rows[i].d, dq);
      const fv = relForce ? parseNumber(rows[i].f) : U.read(rows[i].f, fq);
      if (dv === null || fv === null) return null;
      out.push([dv, fv]);
    }
    return out;
  };

  const preview = (() => {
    const parseSide = (rows: PointRow[]): [number, number][] | null => {
      const out: [number, number][] = [];
      for (let i = 0; i < rows.length; i++) {
        const dv = i === 0 ? 0 : parseNumber(rows[i].d);
        const fv = parseNumber(rows[i].f);
        if (dv === null || fv === null) return null;
        out.push([dv, fv]);
      }
      return out;
    };
    const pos = parseSide(posRows);
    if (!pos) return [];
    const neg = symmetric ? undefined : parseSide(negRows) ?? undefined;
    const yfNum = yieldForce.trim() ? parseNumber(yieldForce) : null;
    const ydNum = yieldDeform.trim() ? parseNumber(yieldDeform) : null;
    const scaleF = relForce && yfNum !== null && yfNum > 0 ? yfNum : 1;
    const scaleD = relDeform && ydNum !== null && ydNum > 0 ? ydNum : 1;
    return hingePreviewCurve(pos, neg, scaleD, scaleF);
  })();

  const yfGiven = yieldForce.trim() !== "" && (parseNumber(yieldForce) ?? 0) > 0;
  const ydGiven = yieldDeform.trim() !== "" && (parseNumber(yieldDeform) ?? 0) > 0;
  const xLabel =
    relDeform && !ydGiven
      ? t(isMom ? "df.hpRelRotAxis" : "df.hpRelDeformAxis")
      : `${isMom ? t("df.lkRotation") : t("lk.pointDeformation")} (${U.label(dq)})`;
  const yLabel =
    relForce && !yfGiven
      ? t(isMom ? "df.hpRelMomentAxis" : "df.hpRelForceAxis")
      : `${isMom ? t("df.lkMoment") : t("lk.pointForce")} (${U.label(fq)})`;

  const save = () => {
    if (prop && !dirty) {
      setError("");
      return;
    }
    const pos = readSide(posRows);
    if (!pos || !validateHingeSide(pos)) return setError(t("err.hingePoints"));
    let neg: [number, number][] | undefined;
    if (!symmetric) {
      const n = readSide(negRows);
      if (!n || !validateHingeSide(n)) return setError(t("err.hingePoints"));
      neg = n;
    }

    const yieldVal: HingeYield = {};
    if (yieldForce.trim()) {
      const yf = U.read(yieldForce, fq);
      if (yf === null || !(yf > 0)) return setError(t("err.hingeYieldPositive"));
      yieldVal.moment = yf;
    }
    if (yieldDeform.trim()) {
      const yd = U.read(yieldDeform, dq);
      if (yd === null || !(yd > 0)) return setError(t("err.hingeYieldPositive"));
      yieldVal.rotation = yd;
    }

    const next: HingeProperty = {
      ...(prop ? structuredClone(prop) : {}),
      id: id.trim(),
      type: hingeTypeOf(direction),
      direction,
      points: pos,
      hysteresis,
    };
    delete next.behaviour;

    if (relForce || relDeform) {
      next.relative = { ...(relForce ? { moment: true } : {}), ...(relDeform ? { rotation: true } : {}) };
    } else {
      delete next.relative;
    }

    if (yieldVal.moment !== undefined || yieldVal.rotation !== undefined) next.yield = yieldVal;
    else delete next.yield;

    if (neg) next.negative = neg;
    else delete next.negative;

    if (beyond === "zero") next.beyond_last = "zero";
    else delete next.beyond_last;

    if (hysteresis === "pivot") {
      const a1 = parseNumber(pivotTexts.alpha1);
      const a2 = parseNumber(pivotTexts.alpha2);
      const b1 = parseNumber(pivotTexts.beta1);
      const b2 = parseNumber(pivotTexts.beta2);
      if (a1 === null || a2 === null || b1 === null || b2 === null || !(a1 > 0 && a2 > 0 && b1 > 0 && b2 > 0)) {
        return setError(t("df.nlPivotPositive"));
      }
      next.pivot = { alpha1: a1, alpha2: a2, beta1: b1, beta2: b2, eta: 0 };
    } else {
      delete next.pivot;
    }

    if (direction === "M2" || direction === "M3") {
      const rawRatio = negLimitRatio.trim();
      const rawRelLen = negLimitRelLen.trim();
      if (rawRatio || rawRelLen) {
        const ratio = parseNumber(rawRatio);
        if (ratio === null || !(ratio > 0)) return setError(t("err.hingeNegLimitRatio"));
        if (rawRelLen) {
          const relLen = parseNumber(rawRelLen);
          if (relLen === null || !(relLen > 0 && relLen <= 1)) return setError(t("err.hingeNegLimitRelLen"));
          next.negative_limit = { ratio, relative_length: relLen };
        } else {
          next.negative_limit = { ratio };
        }
      } else {
        delete next.negative_limit;
      }
    } else {
      delete next.negative_limit;
    }

    if (limitStates.length > 0) {
      const nextLimits: Record<Id, number> = {};
      for (const ls of limitStates) {
        const raw = (limitTexts[ls.id] ?? "").trim();
        if (!raw) continue;
        const lv = relDeform ? parseNumber(raw) : U.read(raw, dq);
        if (lv === null || !(lv > 0)) return setError(t("err.limitPositive", { id: ls.id }));
        nextLimits[ls.id] = lv;
      }
      if (Object.keys(nextLimits).length > 0) next.limits = nextLimits;
      else delete next.limits;
    }

    if (runCommand("hingeProperty.set", { oldId: prop?.id ?? null, property: next })) {
      setError("");
      setDirty(false);
      onSaved(next.id);
    }
  };

  const remove = () => {
    if (prop && runCommand("hingeProperty.delete", { id: prop.id })) onSaved(null);
  };

  const deformColHeader = relDeform
    ? t(isMom ? "df.hpRelRotAxis" : "df.hpRelDeformAxis")
    : `${isMom ? t("df.lkRotation") : t("lk.pointDeformation")} (${U.label(dq)})`;
  const forceColHeader = relForce
    ? t(isMom ? "df.hpRelMomentAxis" : "df.hpRelForceAxis")
    : `${isMom ? t("df.lkMoment") : t("lk.pointForce")} (${U.label(fq)})`;

  const renderPointsTable = (rows: PointRow[], setRows: (next: PointRow[]) => void, prefix: string, ariaLabel: string) => (
    <table className="nl-table" aria-label={ariaLabel}>
      <thead>
        <tr>
          <th>{t("df.hpPointCol")}</th>
          <th>{deformColHeader}</th>
          <th>{forceColHeader}</th>
        </tr>
      </thead>
      <tbody>
        {POINT_LABELS.map((pt, i) => (
          <tr key={pt}>
            <td>{pt}</td>
            <td>
              <input
                aria-label={`${prefix}${pt} ${deformColHeader}`}
                disabled={i === 0}
                title={i === 0 ? t("df.hpBIgnored") : undefined}
                value={i === 0 ? "" : rows[i].d}
                onChange={(e) => { setRows(rows.map((r, j) => (j === i ? { ...r, d: e.target.value } : r))); setDirty(true); }}
              />
            </td>
            <td>
              <input
                aria-label={`${prefix}${pt} ${forceColHeader}`}
                value={rows[i].f}
                onChange={(e) => { setRows(rows.map((r, j) => (j === i ? { ...r, f: e.target.value } : r))); setDirty(true); }}
              />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );

  const needsYieldHint = (relForce && !yieldForce.trim()) || (relDeform && !yieldDeform.trim());

  return (
    <>
      <NumberField label={t("dlg.name")} value={id} onChange={(v) => { setId(v); setDirty(true); }} width={140} />
      <label className="row">
        <span>{t("df.hpDirection")}</span>
        <select aria-label={t("df.hpDirection")} value={direction} onChange={(e) => { setDirection(e.target.value as HingeDirection); setDirty(true); }}>
          {HINGE_DIRS.map((d) => (
            <option key={d} value={d}>{d}</option>
          ))}
        </select>
      </label>
      <div className="row">
        <span>{t("df.hpType")}</span>
        <span className="nl-readonly">{t(isMom ? "df.hpMomentRotation" : "df.hpForceDeformation")}</span>
      </div>

      <label className="check">
        <input type="checkbox" checked={relForce} onChange={(e) => { setRelForce(e.target.checked); setDirty(true); }} /> {t("df.hpRelForce")}
      </label>
      <label className="check">
        <input type="checkbox" checked={relDeform} onChange={(e) => { setRelDeform(e.target.checked); setDirty(true); }} /> {t("df.hpRelDeform")}
      </label>

      <NumberField label={t("df.hpYieldForce")} value={yieldForce} onChange={(v) => { setYieldForce(v); setDirty(true); }} unit={U.label(fq)} width={100} />
      <NumberField label={t("df.hpYieldDeform")} value={yieldDeform} onChange={(v) => { setYieldDeform(v); setDirty(true); }} unit={U.label(dq)} width={100} />
      {needsYieldHint && <p className="hint note">{t("df.hpYieldNeeded")}</p>}

      <div className="row"><span>{t("df.hpPoints")}</span></div>
      {renderPointsTable(posRows, setPosRows, "", t("df.hpPoints"))}
      <p className="hint note">{t("df.hpDropHint")}</p>

      <label className="check">
        <input type="checkbox" checked={symmetric} onChange={(e) => { setSymmetric(e.target.checked); setDirty(true); }} /> {t("df.hpSymmetric")}
      </label>
      {!symmetric && (
        <>
          <div className="row"><span>{t("df.hpNegativePoints")}</span></div>
          {renderPointsTable(negRows, setNegRows, "-", t("df.hpNegativePoints"))}
        </>
      )}

      <label className="row">
        <span>{t("df.hpBeyond")}</span>
        <select aria-label={t("df.hpBeyond")} value={beyond} onChange={(e) => { setBeyond(e.target.value as "extrapolate" | "zero"); setDirty(true); }}>
          <option value="extrapolate">{t("df.hpExtrapolate")}</option>
          <option value="zero">{t("df.hpDropZero")}</option>
        </select>
      </label>

      <label className="row">
        <span>{t("df.lkHysteresis")}</span>
        <select aria-label={t("df.lkHysteresis")} value={hysteresis} onChange={(e) => { setHysteresis(e.target.value as Hysteresis); setDirty(true); }}>
          {HYSTERESIS_OPTIONS.map(([k, label]) => (
            <option key={k} value={k}>{t(label)}</option>
          ))}
        </select>
      </label>

      {hysteresis === "pivot" && (
        <>
          <div className="nl-pivot-grid">
            <NumberField label={t("df.nlAlpha1")} title={t("df.nlAlpha1Tip")} value={pivotTexts.alpha1} onChange={(v) => { setPivotTexts({ ...pivotTexts, alpha1: v }); setDirty(true); }} width={70} />
            <NumberField label={t("df.nlAlpha2")} title={t("df.nlAlpha2Tip")} value={pivotTexts.alpha2} onChange={(v) => { setPivotTexts({ ...pivotTexts, alpha2: v }); setDirty(true); }} width={70} />
            <NumberField label={t("df.nlBeta1")} title={t("df.nlBeta1Tip")} value={pivotTexts.beta1} onChange={(v) => { setPivotTexts({ ...pivotTexts, beta1: v }); setDirty(true); }} width={70} />
            <NumberField label={t("df.nlBeta2")} title={t("df.nlBeta2Tip")} value={pivotTexts.beta2} onChange={(v) => { setPivotTexts({ ...pivotTexts, beta2: v }); setDirty(true); }} width={70} />
          </div>
          <NumberField label={"η"} value="0" onChange={() => {}} disabled width={70} />
          <p className="hint note">{t("df.nlEtaZero")}</p>
        </>
      )}

      {(direction === "M2" || direction === "M3") && (
        <>
          <div className="row"><span>{t("df.hpNegLimit")}</span></div>
          <NumberField label={t("df.hpNegLimitRatio")} value={negLimitRatio} onChange={(v) => { setNegLimitRatio(v); setDirty(true); }} width={90} />
          <NumberField label={t("df.hpNegLimitRelLen")} value={negLimitRelLen} onChange={(v) => { setNegLimitRelLen(v); setDirty(true); }} width={90} />
          <p className="hint note">{t("df.hpNegLimitHint")}</p>
        </>
      )}

      <div className="row"><span>{t("df.lkLimits")}</span></div>
      {limitStates.length > 0 ? (
        <table className="nl-table" aria-label={t("df.lkLimits")}>
          <thead>
            <tr>
              <th>{t("df.nlLimitState")}</th>
              <th>{relDeform ? t("df.lkLimit") : `${t("df.lkLimit")} (${U.label(dq)})`}</th>
            </tr>
          </thead>
          <tbody>
            {limitStates.map((ls) => (
              <tr key={ls.id}>
                <td>{ls.id}</td>
                <td>
                  <input
                    aria-label={`${ls.id} ${t("df.lkLimit")}`}
                    value={limitTexts[ls.id] ?? ""}
                    onChange={(e) => { setLimitTexts({ ...limitTexts, [ls.id]: e.target.value }); setDirty(true); }}
                  />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <>
          <table className="nl-table disabled" aria-label={t("df.lkLimits")}>
            <thead>
              <tr>
                <th>{t("df.nlLimitState")}</th>
                <th>{t("df.lkLimit")}</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <td>—</td>
                <td><input disabled value="" /></td>
              </tr>
            </tbody>
          </table>
          <p className="hint note">{t("df.nlNoLimitStates")}</p>
        </>
      )}

      <PlotPanel
        label={t("df.hpCurve")}
        x={xLabel}
        y={yLabel}
        curves={[{ label: direction, points: preview }]}
        marks={preview.map((_, i) => i)}
        width={360}
        height={200}
      />

      <p className="hint">{t("df.hpHint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>{prop ? t("dlg.apply") : t("dlg.add")}</button>
        {prop && <button onClick={remove}>{t("dlg.delete")}</button>}
      </div>
    </>
  );
}

interface AssignRow {
  property: Id;
  at: string;
  yieldForce: string;
  yieldDeform: string;
}

export function FrameHingesDialog() {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const frames = useStore((s) => s.selection.frames);
  const entries = [
    ...(model.hinge_properties ?? [])
      .filter((p) => isSingleKind(p.type) || effectiveHingeKind(p) === "fiber-frame")
      .map((p) => ({
        id: p.id,
        kind: effectiveHingeKind(p),
        cap: isCapacityEntry(p),
        dir: p.direction ?? ("M3" as HingeDirection),
        label:
          effectiveHingeKind(p) === "fiber-frame"
            ? `${p.id} (fiber-frame)`
            : `${p.id} (${p.direction}${isCapacityEntry(p) ? ", cap" : ""})`,
      })),
    ...(model.hinge_rules ?? [])
      .filter((r) => r.type === "fiber-frame")
      .map((r) => ({
        id: r.id,
        kind: "fiber-frame" as const,
        cap: false,
        dir: "M3" as HingeDirection,
        label: `${r.id} (fiber-frame rule)`,
      })),
  ];
  const byId = new Map(entries.map((p) => [p.id, p]));

  const own = frames.map((fid) => model.frames.find((e) => e.id === fid)?.hinges ?? []);
  const mixed = new Set(own.map((h) => JSON.stringify(h))).size > 1;

  const toRows = (list: FrameHinge[]): AssignRow[] =>
    list.map((h) => {
      const p = byId.get(h.property);
      const dir = p?.dir ?? "M3";
      const yf = yieldForceOf(h.yield);
      const yd = yieldDeformOf(h.yield);
      return {
        property: h.property,
        at: h.at !== undefined ? inputNumber(h.at) : "",
        yieldForce: yf !== undefined ? U.show(yf, hingeForceQuantity(dir)) : "",
        yieldDeform: yd !== undefined ? U.show(yd, hingeDeformQuantity(dir)) : "",
      };
    });

  const [rows, setRows] = useState<AssignRow[]>(() => (mixed ? [] : toRows(own[0] ?? [])));
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  const addRow = () => {
    if (!entries.length) return;
    const first = entries[0];
    setRows([...rows, { property: first.id, at: first.cap ? "" : "0", yieldForce: "", yieldDeform: "" }]);
    setDirty(true);
  };

  const apply = (ok: boolean) => {
    if (!dirty && !mixed) {
      setError("");
      if (ok) close();
      return;
    }
    const parsed: FrameHinge[] = [];
    for (const r of rows) {
      const p = byId.get(r.property);
      if (!p) return setError(t("err.hingePropertyUnknown", { id: r.property }));
      const cap = p.cap;
      const isFf = p.kind === "fiber-frame";
      let atVal: number | undefined;
      if (r.at.trim()) {
        const at = parseNumber(r.at);
        if (at === null || at < 0 || at > 1) return setError(t("err.hingeAtRange"));
        atVal = at;
      } else if (!cap) {
        return setError(t("err.hingeAtRange"));
      }
      const dir = p.dir;
      const y: HingeYield = {};
      if (!cap && !isFf && r.yieldForce.trim()) {
        const yf = U.read(r.yieldForce, hingeForceQuantity(dir));
        if (yf === null || !(yf > 0)) return setError(t("err.hingeYieldPositive"));
        y.moment = yf;
      }
      if (!cap && !isFf && r.yieldDeform.trim()) {
        const yd = U.read(r.yieldDeform, hingeDeformQuantity(dir));
        if (yd === null || !(yd > 0)) return setError(t("err.hingeYieldPositive"));
        y.rotation = yd;
      }
      const row: FrameHinge = { property: r.property };
      if (atVal !== undefined) row.at = atVal;
      if (y.moment !== undefined || y.rotation !== undefined) row.yield = y;
      parsed.push(row);
    }

    const skipped =
      parsed.length > 0
        ? frames.filter((fid) => {
            const f = model.frames.find((e) => e.id === fid);
            return f !== undefined && (f.type === "truss" || !f.section);
          })
        : [];
    if (runCommand("frameHinges.set", { frames, hinges: parsed })) {
      setError("");
      setDirty(false);
      if (skipped.length > 0) useStore.getState().notify(t("fh.skipped", { ids: skipped.join(", ") }));
      if (ok) close();
    }
  };

  return (
    <Dialog
      title={tn("fh.title", frames.length)}
      wide
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>{t("dlg.ok")}</button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      {!entries.length && <p className="hint note">{t("fh.noProps")}</p>}
      <table className="data combo-rows" aria-label={tn("fh.title", frames.length)}>
        <thead>
          <tr>
            <th>{t("fh.property")}</th>
            <th>{t("df.fhAt")}</th>
            <th>{t("fh.yieldForce")}</th>
            <th>{t("fh.yieldDeform")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => {
            const p = byId.get(r.property);
            const dir = p?.dir ?? "M3";
            const noYield = p ? p.cap || p.kind === "fiber-frame" : false;
            const fq = hingeForceQuantity(dir);
            const dq = hingeDeformQuantity(dir);
            return (
              <tr key={i}>
                <td>
                  <select
                    aria-label={`${t("fh.property")} ${i + 1}`}
                    value={r.property}
                    onChange={(e) => { setRows(rows.map((x, k) => (k === i ? { ...x, property: e.target.value } : x))); setDirty(true); }}
                  >
                    {entries.map((hp) => (
                      <option key={hp.id} value={hp.id}>
                        {hp.label}
                      </option>
                    ))}
                  </select>
                </td>
                <td>
                  <input
                    aria-label={`${t("df.fhAt")} ${i + 1}`}
                    value={r.at}
                    onChange={(e) => { setRows(rows.map((x, k) => (k === i ? { ...x, at: e.target.value } : x))); setDirty(true); }}
                    style={{ width: 70 }}
                  />
                </td>
                <td>
                  <input
                    aria-label={`${t("fh.yieldForce")} ${i + 1}`}
                    disabled={noYield}
                    value={noYield ? "" : r.yieldForce}
                    onChange={(e) => { setRows(rows.map((x, k) => (k === i ? { ...x, yieldForce: e.target.value } : x))); setDirty(true); }}
                    style={{ width: 85 }}
                  />{" "}
                  {U.label(fq)}
                </td>
                <td>
                  <input
                    aria-label={`${t("fh.yieldDeform")} ${i + 1}`}
                    disabled={noYield}
                    value={noYield ? "" : r.yieldDeform}
                    onChange={(e) => { setRows(rows.map((x, k) => (k === i ? { ...x, yieldDeform: e.target.value } : x))); setDirty(true); }}
                    style={{ width: 85 }}
                  />{" "}
                  {U.label(dq)}
                </td>
                <td>
                  <button type="button" aria-label={`${t("dlg.delete")} ${i + 1}`} onClick={() => { setRows(rows.filter((_, k) => k !== i)); setDirty(true); }}>
                    {t("dlg.delete")}
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="nl-table-buttons">
        <button type="button" disabled={!entries.length} onClick={addRow}>{t("df.nlAddRow")}</button>
      </div>
      {mixed && <p className="hint note">{t("df.fhMixed")}</p>}
      <p className="hint">{t("fh.hint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}

interface AreaAssignRow {
  property: Id;
  at: "" | WallHingeAt;
}

export function AreaHingesDialog() {
  const model = useStore((s) => s.model);
  const areas = useStore((s) => s.selection.areas);
  const hingeLib = useGeneratedHinges(model);
  const viewModel = viewModelWithLibrary(model, hingeLib);

  const wallOptions: { id: Id; label: string; isCap: boolean }[] = [
    ...(viewModel.hinge_properties ?? [])
      .filter((p) => effectiveHingeKind(p) === "fiber-wall" || (isSingleKind(p.type) && isCapacityEntry(p) && isWallAction(p.direction)))
      .map((p) => ({
        id: p.id,
        label: effectiveHingeKind(p) === "fiber-wall" ? `${p.id} (fiber-wall)` : `${p.id} (${p.direction}, cap)`,
        isCap: isCapacityEntry(p),
      })),
    ...(viewModel.hinge_rules ?? [])
      .filter((r) => r.type === "fiber-wall")
      .map((r) => ({ id: r.id, label: `${r.id} (rule)`, isCap: false })),
  ];

  const own = areas.map((aid) => viewModel.areas.find((a) => a.id === aid)?.hinges ?? []);
  const mixed = new Set(own.map((h) => JSON.stringify(h))).size > 1;

  const [rows, setRows] = useState<AreaAssignRow[]>(() =>
    mixed ? [] : (own[0] ?? []).map((h) => ({ property: h.property, at: h.at ?? "" })),
  );
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (dirty || !hingeLib.migrated) return;
    const nextOwn = areas.map((aid) => viewModel.areas.find((a) => a.id === aid)?.hinges ?? []);
    const nextMixed = new Set(nextOwn.map((h) => JSON.stringify(h))).size > 1;
    setRows(nextMixed ? [] : (nextOwn[0] ?? []).map((h) => ({ property: h.property, at: h.at ?? "" })));
  }, [hingeLib.migrated, dirty, areas, viewModel]);

  const addRow = () => {
    if (!wallOptions.length) return;
    setDirty(true);
    setRows([...rows, { property: wallOptions[0].id, at: "" }]);
  };

  const apply = (ok: boolean) => {
    if (!dirty) {
      setError("");
      if (ok) close();
      return;
    }
    const parsed: AreaHinge[] = rows.map((r) => (r.at ? { property: r.property, at: r.at } : { property: r.property }));
    if (runCommand("areaHinges.set", { areas, hinges: parsed, ...(hingeLib.migrated ? { migrated: hingeLib.migrated } : {}) })) {
      setError("");
      setDirty(false);
      if (ok) close();
    }
  };

  return (
    <Dialog
      title={t("ah.title", { n: areas.length })}
      wide
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>{t("dlg.ok")}</button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      {!wallOptions.length && <p className="hint note">{t("ah.noProps")}</p>}
      <table className="data combo-rows" aria-label={t("ah.title", { n: areas.length })}>
        <thead>
          <tr>
            <th>{t("ah.property")}</th>
            <th>{t("ah.at")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => {
            const entry = findHingeEntry(viewModel, r.property);
            const isCap = entry ? isCapacityEntry(entry.item) : false;
            return (
              <tr key={i}>
                <td>
                  <select
                    aria-label={`${t("ah.property")} ${i + 1}`}
                    value={r.property}
                    onChange={(e) => {
                      setDirty(true);
                      setRows(rows.map((x, k) => (k === i ? { ...x, property: e.target.value } : x)));
                    }}
                  >
                    {wallOptions.map((o) => (
                      <option key={o.id} value={o.id}>{o.label}</option>
                    ))}
                  </select>
                </td>
                <td>
                  <select
                    aria-label={`${t("ah.at")} ${i + 1}`}
                    disabled={!isCap}
                    value={isCap ? r.at : ""}
                    onChange={(e) => {
                      setDirty(true);
                      setRows(rows.map((x, k) => (k === i ? { ...x, at: e.target.value as "" | WallHingeAt } : x)));
                    }}
                  >
                    <option value="">{t("ah.atBoth")}</option>
                    <option value="top">{t("ah.atTop")}</option>
                    <option value="bottom">{t("ah.atBottom")}</option>
                  </select>
                </td>
                <td>
                  <button
                    type="button"
                    aria-label={`${t("dlg.delete")} ${i + 1}`}
                    onClick={() => {
                      setDirty(true);
                      setRows(rows.filter((_, k) => k !== i));
                    }}
                  >
                    {t("dlg.delete")}
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="nl-table-buttons">
        <button type="button" disabled={!wallOptions.length} onClick={addRow}>{t("df.nlAddRow")}</button>
      </div>
      {mixed && <p className="hint note">{t("ah.mixed")}</p>}
      <p className="hint">{t("ah.hint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
