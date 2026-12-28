// The case set's forms: a modal case in Define > Load Cases (its vectors, modes,
// mass source and starting stiffness) and Define > Mass Sources (the named sources, the first the default).

import { useState } from "react";

import { runCommand } from "../../commands/registry";
import { t } from "../../i18n";
import { massSourceIds } from "../../model/caseSet";
import { namedMassSources, stiffnessCases } from "../../model/ops";
import { isStagedCase } from "../../model/stages";
import type { MassSource, ModalCase } from "../../model/types";
import { inputNumber } from "../../units/numbers";
import { useStore } from "../../state/store";
import { Dialog, NumberField, parseNumber } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";
import { RitzStarts, readStarts, startRows, type StartRow } from "./ModalDialogs";
import { runInForm } from "./runInForm";

/** The starting stiffness as the form's drop-down keeps it: the model's (""), unstressed, or a case's end (its name). */
export const UNSTRESSED = "\u0001unstressed";

/** Pure builder behind ModalCaseForm's Apply button. */
export function buildModalCaseSpec(input: {
  id: string;
  ritz: boolean;
  modes: string;
  starts: StartRow[];
  source: string;
  stiffness: string;
}): ModalCase {
  const n = parseNumber(input.modes);
  const mc: ModalCase = { id: input.id, modes: n ?? NaN };
  if (input.ritz) {
    mc.type = "ritz";
    mc.starts = readStarts(input.starts);
  }
  if (input.source) mc.mass_source = input.source;
  if (input.stiffness === UNSTRESSED) mc.stiffness = "unstressed";
  else if (input.stiffness) mc.stiffness_from = input.stiffness;
  return mc;
}

/** A modal case in Define > Load Cases. */
export function ModalCaseForm({ modalCase, onSaved, typeSelect }: { modalCase?: ModalCase; onSaved(id: string | null): void; typeSelect?: React.ReactNode }) {
  const model = useStore((s) => s.model);
  const [id, setId] = useState(modalCase?.id ?? "");
  const [ritz, setRitz] = useState(modalCase?.type === "ritz");
  const [modes, setModes] = useState(String(modalCase?.modes ?? 12));
  const [starts, setStarts] = useState<StartRow[]>(() => startRows(modalCase));
  const [source, setSource] = useState(modalCase?.mass_source ?? "");
  const [stiffness, setStiffness] = useState(modalCase?.stiffness === "unstressed" ? UNSTRESSED : (modalCase?.stiffness_from ?? ""));
  const [error, setError] = useState("");
  const sources = massSourceIds(model);
  const firstSource = namedMassSources(model)[0].id;
  const ends = [...new Set([...stiffnessCases(model, null), ...(modalCase?.stiffness_from ? [modalCase.stiffness_from] : [])])];
  const save = () => {
    const mc = buildModalCaseSpec({ id, ritz, modes, starts, source, stiffness });
    if (runInForm(() => runCommand("modalCase.set", { oldId: modalCase?.id ?? null, modalCase: mc }), setError)) onSaved(id.trim());
  };
  return (
    <div className="define-form">
      <h4>{modalCase ? t("mc.case", { id: modalCase.id }) : t("mc.new")}</h4>
      {typeSelect}
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      <label className="row">
        <span>{t("mc.type")}</span>
        <select aria-label={t("mc.type")} value={ritz ? "ritz" : "eigen"} onChange={(e) => setRitz(e.target.value === "ritz")}>
          <option value="eigen">{t("mass.eigen")}</option>
          <option value="ritz">{t("mass.ritz")}</option>
        </select>
      </label>
      <NumberField label={t("mass.modes")} value={modes} onChange={setModes} width={70} />
      {ritz && <RitzStarts starts={starts} setStarts={setStarts} />}
      <label className="row">
        <span>{t("mc.massSource")}</span>
        <select aria-label={t("mc.massSource")} value={source} onChange={(e) => setSource(e.target.value)}>
          <option value="">{t("mc.massDefault", { id: firstSource })}</option>
          {[...new Set([...sources, ...(source ? [source] : [])])].map((x) => (
            <option key={x} value={x}>
              {x}
            </option>
          ))}
        </select>
      </label>
      <label className="row">
        <span>{t("lc.stiffnessFrom")}</span>
        <select aria-label={t("lc.stiffnessFrom")} value={stiffness} onChange={(e) => setStiffness(e.target.value)}>
          <option value="">{t("lc.stiffnessModel")}</option>
          <option value={UNSTRESSED}>{t("lc.stiffnessUnstressed")}</option>
          {ends.map((x) => {
            const isCracked = model.load_cases.some((lc) => lc.id === x && !!lc.cracked);
            return (
              <option key={x} value={x}>
                {isCracked ? t("lc.stiffnessCracked", { id: x }) : t("lc.stiffnessEnd", { id: x })}
              </option>
            );
          })}
        </select>
      </label>
      {stiffness && stiffness !== UNSTRESSED && isStagedCase(model.load_cases.find((lc) => lc.id === stiffness)) && (
        <p className="hint note">{t("lc.stiffnessStagedHint", { id: stiffness })}</p>
      )}
      <p className="hint">{t("lc.stiffnessCrackedHint")}</p>
      <p className="hint">{t("mc.hint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {modalCase ? t("dlg.apply") : t("dlg.add")}
        </button>
        {modalCase && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("modalCase.delete", { id: modalCase.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Define > Mass Sources: the named mass sources, the first the default one. */
export function MassSourcesDialog() {
  const model = useStore((s) => s.model);
  const list = namedMassSources(model);
  const [selected, setSelected] = useState<string | null>(() => initialItem(list));
  const current = list.find((s) => s.id === selected);
  // A source saved under a name the model does not keep (the only one, named by no modal case) shows as the default.
  const saved = (id: string | null) => {
    const now = namedMassSources(useStore.getState().model);
    setSelected(id === null || now.some((s) => s.id === id) ? id : now[0].id);
  };
  return (
    <Dialog title={t("ms.title")} wide buttons={<button onClick={() => useStore.getState().openDialog(null)}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("ms.list")} items={list.map((s) => s.id)} selected={selected} onSelect={setSelected} />
        <MassSourceForm key={selected ?? "(new)"} source={current} onSaved={saved} />
      </div>
    </Dialog>
  );
}

function MassSourceForm({ source, onSaved }: { source?: MassSource & { id: string }; onSaved(id: string | null): void }) {
  const model = useStore((s) => s.model);
  const [id, setId] = useState(source?.id ?? "");
  const [flags, setFlags] = useState({
    elements: source?.elements !== false,
    joint_masses: source?.joint_masses !== false,
    lateral_only: source?.lateral_only !== false,
    lump_at_stories: source?.lump_at_stories !== false,
  });
  const [pieces, setPieces] = useState(source?.frame_mass === "pieces");
  const [loads, setLoads] = useState<{ pattern: string; scale: string }[]>(() => (source?.loads ?? []).map((l) => ({ pattern: l.pattern, scale: inputNumber(l.scale) })));
  const [error, setError] = useState("");
  const flagLabels: [keyof typeof flags, string][] = [
    ["elements", t("mass.elements")],
    ["joint_masses", t("mass.joints")],
    ["lateral_only", t("mass.lateral")],
    ["lump_at_stories", t("mass.lump")],
  ];
  const save = () => {
    const list: { pattern: string; scale: number }[] = [];
    for (const l of loads) {
      const s = parseNumber(l.scale);
      if (s === null) return setError(t("err.massScale"));
      list.push({ pattern: l.pattern, scale: s });
    }
    const src = { id, ...flags, ...(pieces ? { frame_mass: "pieces" as const } : {}), loads: list };
    if (runInForm(() => runCommand("massSource.set", { oldId: source?.id ?? null, source: src }), setError)) onSaved(id.trim());
  };
  return (
    <div className="define-form">
      <h4>{source ? t("ms.source", { id: source.id }) : t("ms.new")}</h4>
      <NumberField label={t("dlg.name")} value={id} onChange={setId} width={140} />
      {flagLabels.map(([k, label]) => (
        <label key={k} className="check">
          <input type="checkbox" checked={flags[k]} onChange={(e) => setFlags({ ...flags, [k]: e.target.checked })} /> {label}
        </label>
      ))}
      <label className="check">
        <input type="checkbox" checked={pieces} onChange={(e) => setPieces(e.target.checked)} /> {t("mass.framePieces")}
      </label>
      <h4>{t("mass.fromPatterns")}</h4>
      {loads.map((l, i) => (
        <div key={i} className="row">
          <select aria-label={t("mass.pattern", { n: i + 1 })} value={l.pattern} onChange={(e) => setLoads(loads.map((x, k) => (k === i ? { ...x, pattern: e.target.value } : x)))}>
            {model.load_patterns.map((c) => (
              <option key={c.id}>{c.id}</option>
            ))}
          </select>
          <NumberField label={t("mass.scale", { n: i + 1 })} value={l.scale} onChange={(v) => setLoads(loads.map((x, k) => (k === i ? { ...x, scale: v } : x)))} width={70} />
          <button onClick={() => setLoads(loads.filter((_, k) => k !== i))}>{t("dlg.delete")}</button>
        </div>
      ))}
      <button disabled={!model.load_patterns.length} onClick={() => setLoads([...loads, { pattern: model.load_patterns[0]?.id ?? "", scale: "1" }])}>
        {t("mass.addPattern")}
      </button>
      <p className="hint">{t("ms.hint")}</p>
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {source ? t("dlg.apply") : t("dlg.add")}
        </button>
        {source && (
          <button
            onClick={() => {
              if (runInForm(() => runCommand("massSource.delete", { id: source.id }), setError)) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}
