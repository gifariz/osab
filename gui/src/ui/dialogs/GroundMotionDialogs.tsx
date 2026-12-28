// Define > Ground Motions and Define > Record Sets: a motion is one or two time
// functions (the second optional) with their unit and the motion's factor; a record set lists motions with its
// target spectrum, its spectrum rule, damping, periods and ratio (proposals the user may change), and makes its
// combinations for the user: per record gravity plus the record, then the mean of those with its rule asked.

import { useEffect, useState } from "react";

import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { casesOfMotions } from "../../model/ops";
import { proposedPeriods } from "../../model/timeHistory";
import type { GroundMotion, RecordSet } from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";
import { EmptyListHint } from "./EmptyListHint";
import { RecordScaling } from "./RecordScaling";
import { runInForm } from "./runInForm";

const close = () => useStore.getState().openDialog(null);

/** The units a record's values come in, as factors to m/s² (the model's acceleration unit). */
const UNITS: [string, number][] = [
  ["g", 9.80665],
  ["m/s²", 1],
  ["cm/s²", 0.01],
];

/** Define > Ground Motions. */
export function GroundMotionsDialog() {
  const model = useStore((s) => s.model);
  const list = model.ground_motions ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  return (
    <Dialog title={t("gm.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("gm.list")} items={list.map((g) => g.id)} selected={selected} onSelect={setSelected} />
        <MotionForm key={selected ?? "(new)"} motion={list.find((g) => g.id === selected)} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

function MotionForm({ motion, onSaved }: { motion?: GroundMotion; onSaved(id: string | null): void }) {
  const model = useStore((s) => s.model);
  const fns = (model.time_functions ?? []).map((f) => f.id);
  const [id, setId] = useState(motion?.id ?? "");
  const [h1, setH1] = useState(motion?.h1 ?? fns[0] ?? "");
  // The first function defined while this form is open (Time Functions beside it): the first component.
  const first = fns[0] ?? "";
  useEffect(() => {
    if (!h1 && first) setH1(first);
  }, [h1, first]);
  const [h2, setH2] = useState(motion?.h2 ?? "");
  // A new motion's values come in g; one without a unit has them in the model's.
  const unit0 = motion ? (motion.unit ?? 1) : 9.80665;
  const [unitKind, setUnitKind] = useState(UNITS.find(([, v]) => v === unit0)?.[0] ?? "other");
  const [unit, setUnit] = useState(inputNumber(unit0));
  const [scale, setScale] = useState(inputNumber(motion?.scale ?? 1));
  const [error, setError] = useState("");
  const save = () => {
    const u = unitKind === "other" ? parseNumber(unit) : UNITS.find(([k]) => k === unitKind)![1];
    const s = parseNumber(scale);
    if (u === null || s === null) return setError(t("dlg.enterNumbers"));
    const g: GroundMotion = { id, h1, ...(h2 ? { h2 } : {}), unit: u, scale: s };
    if (runInForm(() => runCommand("groundMotion.set", { oldId: motion?.id ?? null, motion: g }), setError)) onSaved(id.trim());
  };
  const fnSelect = (label: string, value: string, set: (v: string) => void, none: boolean) => (
    <label className="row">
      <span>{label}</span>
      <select aria-label={label} value={value} onChange={(e) => set(e.target.value)}>
        {none && <option value="">{t("gm.none")}</option>}
        {!none && !value && <option value="" disabled />}
        {[...new Set([...fns, ...(value ? [value] : [])])].map((x) => (
          <option key={x}>{x}</option>
        ))}
      </select>
    </label>
  );
  return (
    <div className="define-form">
      <h4>{motion ? t("gm.one", { id: motion.id }) : t("gm.new")}</h4>
      {fns.length === 0 && <EmptyListHint text={t("tfx.noFunctions")} button={t("tfx.openFunctions")} dialog="timeFunctions" />}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      {fnSelect(t("gm.h1"), h1, setH1, false)}
      {fnSelect(t("gm.h2"), h2, setH2, true)}
      <label className="row">
        <span>{t("gm.unit")}</span>
        <select aria-label={t("gm.unit")} value={unitKind} onChange={(e) => setUnitKind(e.target.value)}>
          {UNITS.map(([k]) => (
            <option key={k} value={k}>
              {k}
            </option>
          ))}
          <option value="other">{t("gm.unitOther")}</option>
        </select>
      </label>
      {unitKind === "other" && <NumberField label={t("gm.unitFactor")} value={unit} onChange={setUnit} unit="m/s²" width={80} />}
      <NumberField label={t("gm.scale")} value={scale} onChange={setScale} width={80} />
      <p className="hint">{t("gm.hint")}</p>
      {!h1 && fns.length > 0 && <p className="hint note">{t("tfx.chooseComponent")}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save} disabled={!h1}>
          {motion ? t("dlg.apply") : t("dlg.add")}
        </button>
        {motion && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("groundMotion.delete", { id: motion.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Define > Record Sets. */
export function RecordSetsDialog() {
  const model = useStore((s) => s.model);
  const list = model.record_sets ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  return (
    <Dialog title={t("rset.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("rset.list")} items={list.map((s) => s.id)} selected={selected} onSelect={setSelected} />
        <SetForm key={selected ?? "(new)"} set={list.find((s) => s.id === selected)} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

function SetForm({ set, onSaved }: { set?: RecordSet; onSaved(id: string | null): void }) {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const motions = (model.ground_motions ?? []).map((g) => g.id);
  const functions = (model.spectrum_functions ?? []).map((f) => f.id);
  const proposal = proposedPeriods(results?.modal?.modes);
  const [id, setId] = useState(set?.id ?? "");
  const [chosen, setChosen] = useState<string[]>(set?.motions ?? motions);
  const [target, setTarget] = useState(set?.target.function ?? functions[0] ?? "");
  const [targetScale, setTargetScale] = useState(inputNumber(set?.target.scale ?? 9.80665));
  const [rule, setRule] = useState<RecordSet["spectrum"]>(set?.spectrum ?? "maximum-direction");
  const [damping, setDamping] = useState(inputNumber(set?.damping ?? 0.05));
  const [t1, setT1] = useState(set ? inputNumber(set.periods[0]) : proposal ? inputNumber(Number(proposal.range[0].toPrecision(3))) : "");
  const [t2, setT2] = useState(set ? inputNumber(set.periods[1]) : proposal ? inputNumber(Number(proposal.range[1].toPrecision(3))) : "");
  const [ratio, setRatio] = useState(inputNumber(set?.ratio ?? 0.9));
  // The combinations made for the user.
  const combos = [...model.load_cases.map((c) => c.id), ...model.load_combinations.filter((c) => c.type !== "mean").map((c) => c.id)];
  const [gravity, setGravity] = useState("");
  const [cases, setCases] = useState<string[]>(() => casesOfMotions(model, set?.motions ?? motions));
  const [mean, setMean] = useState(set?.mean ?? (set ? `${set.id}-mean` : ""));
  const [of, setOf] = useState<"" | "peaks" | "extremes">(() => (set?.mean ? (model.load_combinations.find((c) => c.id === set.mean)?.of ?? "") : ""));
  const [error, setError] = useState("");
  const allCases = (model.history_cases ?? []).map((c) => c.id);

  const build = (): RecordSet | null => {
    const v = [targetScale, damping, t1, t2, ratio].map((x) => parseNumber(x));
    if (v.some((x) => x === null)) return null;
    return { id, motions: chosen, target: { function: target, scale: v[0]! }, spectrum: rule, damping: v[1]!, periods: [v[2]!, v[3]!], ratio: v[4]!, ...(set?.mean && model.load_combinations.some((c) => c.id === set.mean) ? { mean: set.mean } : {}) };
  };
  const save = () => {
    const s = build();
    if (!s) return setError(t("dlg.enterNumbers"));
    if (runInForm(() => runCommand("recordSet.set", { oldId: set?.id ?? null, set: s }), setError)) onSaved(id.trim());
  };
  const make = () => {
    if (!set) return;
    if (!of) return setError(t("rset.chooseOf"));
    runInForm(() => runCommand("recordSet.makeCombinations", { set: set.id, gravity: gravity || null, cases, mean: mean.trim(), of }), setError);
  };
  const toggle = (list: string[], x: string, on: boolean) => (on ? [...list, x] : list.filter((y) => y !== x));

  return (
    <div className="define-form">
      <h4>{set ? t("rset.one", { id: set.id }) : t("rset.new")}</h4>
      {motions.length === 0 && <EmptyListHint text={t("tfx.noMotions")} button={t("tfx.openMotions")} dialog="groundMotions" />}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <div className="row checks">
        <span>{t("rset.motions")}</span>
        {motions.map((x) => (
          <label key={x} className="check">
            <input type="checkbox" aria-label={t("rset.motion", { id: x })} checked={chosen.includes(x)} onChange={(e) => setChosen(toggle(chosen, x, e.target.checked))} /> {x}
          </label>
        ))}
      </div>
      <label className="row">
        <span>{t("rset.target")}</span>
        <select aria-label={t("rset.target")} value={target} onChange={(e) => setTarget(e.target.value)}>
          {[...new Set([...functions, ...(target ? [target] : [])])].map((x) => (
            <option key={x}>{x}</option>
          ))}
        </select>
      </label>
      <NumberField label={t("rset.targetScale")} value={targetScale} onChange={setTargetScale} width={80} />
      <label className="row">
        <span>{t("rset.rule")}</span>
        <select aria-label={t("rset.rule")} value={rule} onChange={(e) => setRule(e.target.value as RecordSet["spectrum"])}>
          <option value="maximum-direction">{t("rset.ruleMax")}</option>
          <option value="srss">{t("rset.ruleSrss")}</option>
        </select>
      </label>
      <div className="row">
        <NumberField label={t("rset.damping")} value={damping} onChange={setDamping} width={60} />
        <NumberField label={t("rset.ratio")} value={ratio} onChange={setRatio} width={60} />
      </div>
      <div className="row">
        <NumberField label={t("rset.t1")} value={t1} onChange={setT1} unit="s" width={60} />
        <NumberField label={t("rset.t2")} value={t2} onChange={setT2} unit="s" width={60} />
      </div>
      {proposal && <p className="hint note">{t("rset.proposal", { tx: inputNumber(Number(proposal.tx.toPrecision(3))), ty: inputNumber(Number(proposal.ty.toPrecision(3))) })}</p>}
      <p className="hint">{t("rset.hint")}</p>
      <div className="buttons">
        <button className="primary" onClick={save}>
          {set ? t("dlg.apply") : t("dlg.add")}
        </button>
        {set && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("recordSet.delete", { id: set.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
      {set && <RecordScaling set={set} />}
      {set && (
        <>
          <h4>{t("rset.combos")}</h4>
          <label className="row">
            <span>{t("rset.gravity")}</span>
            <select aria-label={t("rset.gravity")} value={gravity} onChange={(e) => setGravity(e.target.value)}>
              <option value="">{t("rset.noGravity")}</option>
              {combos.map((x) => (
                <option key={x}>{x}</option>
              ))}
            </select>
          </label>
          <div className="row checks">
            <span>{t("rset.cases")}</span>
            {allCases.map((x) => (
              <label key={x} className="check">
                <input type="checkbox" aria-label={t("rset.case", { id: x })} checked={cases.includes(x)} onChange={(e) => setCases(toggle(cases, x, e.target.checked))} /> {x}
              </label>
            ))}
          </div>
          <NumberField label={t("rset.meanName")} value={mean} onChange={setMean} width={140} />
          <label className="row">
            <span>{t("df.comboOf")}</span>
            <select aria-label={t("df.comboOf")} value={of} onChange={(e) => setOf(e.target.value as "" | "peaks" | "extremes")}>
              <option value="">{t("df.comboOfChoose")}</option>
              <option value="peaks">{t("df.comboOfPeaks")}</option>
              <option value="extremes">{t("df.comboOfExtremes")}</option>
            </select>
          </label>
          <button onClick={make}>{t("rset.make")}</button>
          <p className="hint">{t("rset.combosHint")}</p>
        </>
      )}
      {error && <p className="error">{error}</p>}
    </div>
  );
}
