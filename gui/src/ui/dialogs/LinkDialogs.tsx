// Define > Link Properties: linear link properties, each direction fixed, a spring or free; U1 may carry a gap,
// hook or multilinear elastic law, and any non-fixed direction (U1-R3) may carry a plastic law with hysteresis,
// optional pivot factors, deformation limits and a curve preview in the plot panel.

import { useState } from "react";

import { runCommand } from "../../commands/registry";
import { t, tn, type Key } from "../../i18n";
import { defaultPlasticPoints, linkDeformQuantity, linkForceQuantity, validatePlasticPoints } from "../../model/hingeLaws";
import { LINK_DIRS, type Hysteresis, type Id, type LinkDir, type LinkProperty, type PlasticLaw } from "../../model/types";
import { useStore } from "../../state/store";
import { inputNumber } from "../../units/numbers";
import { useUnits } from "../../units/useUnits";
import type { Quantity } from "../../units/units";
import { useWindowItem, Dialog, NumberField, parseNumber } from "../Dialog";
import { PlotPanel } from "../plot/PlotPanel";
import { ListPicker } from "./DefineDialogs";

const close = () => useStore.getState().openDialog(null);

type DirKind = "free" | "fixed" | "spring";
type LawKind = "none" | "gap" | "hook" | "multilinear" | "plastic";

/** A new multilinear law's points (deformation in m, force in kN): yielding both ways, as a start to edit. */
const DEFAULT_POINTS: [number, number][] = [
  [-0.02, -100],
  [-0.005, -80],
  [0, 0],
  [0.005, 80],
  [0.02, 100],
];

const HYSTERESIS_OPTIONS: [Hysteresis, Key][] = [
  ["kinematic", "df.nlHysKinematic"],
  ["isotropic", "df.nlHysIsotropic"],
  ["takeda", "df.nlHysTakeda"],
  ["pivot", "df.nlHysPivot"],
];

const LAW_LABELS: Record<LawKind, Key> = {
  none: "df.lkNone",
  gap: "df.lkGap",
  hook: "df.lkHook",
  multilinear: "df.lkMultilinear",
  plastic: "df.lkPlastic",
};

/** The unit of a direction's stiffness. */
const quantity = (d: LinkDir): Quantity => (d.startsWith("U") ? "transStiffness" : "rotStiffness");

interface DirLawState {
  kind: LawKind;
  stiffness: string;
  opening: string;
  points: { d: string; f: string }[];
  hysteresis: Hysteresis;
  pivot: { alpha1: string; alpha2: string; beta1: string; beta2: string };
  limits: Record<string, string>;
}

export function LinkPropertiesDialog() {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const list = model.link_properties ?? [];
  const limitStates = model.limit_states ?? [];
  const ids = list.map((p) => p.id);
  const item = useWindowItem();
  const [selected, setSelected] = useState<Id | null>(item && ids.includes(item) ? item : (ids[0] ?? null));

  const kindsOf = (p?: LinkProperty) =>
    Object.fromEntries(LINK_DIRS.map((d) => [d, p?.fixed?.includes(d) ? "fixed" : p?.stiffness?.[d] !== undefined ? "spring" : "free"])) as Record<LinkDir, DirKind>;
  const valuesOf = (p?: LinkProperty) =>
    Object.fromEntries(LINK_DIRS.map((d) => [d, U.show(p?.stiffness?.[d] ?? 0, quantity(d))])) as Record<LinkDir, string>;

  const dirLawOf = (p: LinkProperty | undefined, d: LinkDir): DirLawState => {
    const raw = p?.nonlinear?.[d];
    const dq = linkDeformQuantity(d);
    const fq = linkForceQuantity(d);
    const gh = raw && (raw.law === "gap" || raw.law === "hook") ? raw : undefined;
    const pl = raw?.law === "plastic" ? raw : undefined;
    const pts =
      raw?.law === "multilinear" || raw?.law === "plastic"
        ? raw.points
        : d === "U1"
          ? DEFAULT_POINTS
          : defaultPlasticPoints(d);
    const limits: Record<string, string> = {};
    for (const ls of limitStates) {
      const v = pl?.limits?.[ls.id];
      limits[ls.id] = v !== undefined ? U.show(v, dq) : "";
    }
    return {
      kind: (raw ? raw.law : "none") as LawKind,
      stiffness: U.show(gh?.stiffness ?? 0, "transStiffness"),
      opening: U.show(gh?.opening ?? 0, "distance"),
      points: pts.map(([x, y]) => ({ d: U.show(x, dq), f: U.show(y, fq) })),
      hysteresis: pl?.hysteresis ?? "kinematic",
      pivot: {
        alpha1: inputNumber(pl?.pivot?.alpha1 ?? 10),
        alpha2: inputNumber(pl?.pivot?.alpha2 ?? 10),
        beta1: inputNumber(pl?.pivot?.beta1 ?? 0.5),
        beta2: inputNumber(pl?.pivot?.beta2 ?? 0.5),
      },
      limits,
    };
  };

  const lawsOf = (p?: LinkProperty) => Object.fromEntries(LINK_DIRS.map((d) => [d, dirLawOf(p, d)])) as Record<LinkDir, DirLawState>;

  const current = list.find((p) => p.id === selected);
  const [name, setName] = useState(current?.id ?? "");
  const [kinds, setKinds] = useState(() => kindsOf(current));
  const [values, setValues] = useState(() => valuesOf(current));
  const [dj, setDj] = useState(() => [U.show(current?.dj2 ?? 0, "distance"), U.show(current?.dj3 ?? 0, "distance")]);
  const [lawDir, setLawDir] = useState<LinkDir>("U1");
  const [laws, setLaws] = useState<Record<LinkDir, DirLawState>>(() => lawsOf(current));
  const [dirty, setDirty] = useState(false);

  const pick = (id: Id | null) => {
    setSelected(id);
    const p = list.find((x) => x.id === id);
    setName(p?.id ?? "");
    setKinds(kindsOf(p));
    setValues(valuesOf(p));
    setDj([U.show(p?.dj2 ?? 0, "distance"), U.show(p?.dj3 ?? 0, "distance")]);
    setLaws(lawsOf(p));
    setLawDir("U1");
    setDirty(false);
  };

  const curLaw = laws[lawDir];
  const updateCurLaw = (patch: Partial<DirLawState>) => {
    setLaws({ ...laws, [lawDir]: { ...curLaw, ...patch } });
    setDirty(true);
  };

  const changeLawKind = (next: LawKind) => {
    const dq = linkDeformQuantity(lawDir);
    const fq = linkForceQuantity(lawDir);
    const prev = curLaw;
    const points =
      next === "plastic" && prev.kind !== "plastic" && prev.kind !== "multilinear"
        ? defaultPlasticPoints(lawDir).map(([x, y]) => ({ d: U.show(x, dq), f: U.show(y, fq) }))
        : prev.points;
    updateCurLaw({ kind: next, points });
  };

  const readPoints = (rows: { d: string; f: string }[], d: LinkDir): [number, number][] | null => {
    const dq = linkDeformQuantity(d);
    const fq = linkForceQuantity(d);
    const out: [number, number][] = [];
    for (const r of rows) {
      const dv = U.read(r.d, dq);
      const fv = U.read(r.f, fq);
      if (dv === null || fv === null) return null;
      out.push([dv, fv]);
    }
    return out;
  };

  const save = () => {
    if (selected && !dirty) return;
    // Start from the saved property so any unshown fields are preserved.
    const prop: LinkProperty = {
      ...(current ? structuredClone(current) : {}),
      id: name,
      fixed: LINK_DIRS.filter((d) => kinds[d] === "fixed"),
      stiffness: {},
    };
    for (const d of LINK_DIRS) {
      if (kinds[d] !== "spring") continue;
      const v = U.read(values[d], quantity(d), true);
      if (v === null || v < 0) return useStore.getState().notify(t("err.linkStiffness"), "error");
      prop.stiffness![d] = v;
    }
    const [dj2, dj3] = dj.map((x) => U.read(x, "distance", true));
    if (dj2 === null || dj3 === null) return useStore.getState().notify(t("err.linkStiffness"), "error");
    prop.dj2 = dj2;
    prop.dj3 = dj3;

    const nonlinear: NonNullable<LinkProperty["nonlinear"]> = {};
    for (const d of LINK_DIRS) {
      const st = laws[d];
      if (st.kind === "none") continue;
      if (kinds[d] === "fixed") {
        // Let the command / op report fixed-direction law conflict if the user explicitly kept a law on U1.
        if (st.kind === "plastic") return useStore.getState().notify(t("err.linkLawFixed", { dir: d }), "error");
      }
      if (st.kind === "multilinear") {
        const pts = readPoints(st.points, d);
        if (!pts) return useStore.getState().notify(t("err.lawPointsNumbers", { dir: d }), "error");
        nonlinear[d] = { law: "multilinear", points: pts };
      } else if (st.kind === "plastic") {
        const pts = readPoints(st.points, d);
        if (!pts || !validatePlasticPoints(pts)) return useStore.getState().notify(t("df.lkPlasticRule", { dir: d }), "error");
        const prevPlastic = current?.nonlinear?.[d]?.law === "plastic" ? (current.nonlinear[d] as PlasticLaw) : undefined;
        const pl: PlasticLaw = {
          ...(prevPlastic ? structuredClone(prevPlastic) : {}),
          law: "plastic",
          points: pts,
          hysteresis: st.hysteresis,
        };
        if (st.hysteresis === "pivot") {
          const a1 = parseNumber(st.pivot.alpha1);
          const a2 = parseNumber(st.pivot.alpha2);
          const b1 = parseNumber(st.pivot.beta1);
          const b2 = parseNumber(st.pivot.beta2);
          if (a1 === null || a2 === null || b1 === null || b2 === null || !(a1 > 0 && a2 > 0 && b1 > 0 && b2 > 0)) {
            return useStore.getState().notify(t("df.nlPivotPositive"), "error");
          }
          pl.pivot = { alpha1: a1, alpha2: a2, beta1: b1, beta2: b2, eta: 0 };
        } else {
          delete pl.pivot;
        }
        if (limitStates.length > 0) {
          const dq = linkDeformQuantity(d);
          const nextLimits: Record<Id, number> = {};
          for (const ls of limitStates) {
            const raw = (st.limits[ls.id] ?? "").trim();
            if (!raw) continue;
            const lv = U.read(raw, dq);
            if (lv === null || !(lv > 0)) return useStore.getState().notify(t("err.limitPositive", { id: ls.id }), "error");
            nextLimits[ls.id] = lv;
          }
          if (Object.keys(nextLimits).length > 0) pl.limits = nextLimits;
          else delete pl.limits;
        }
        nonlinear[d] = pl;
      } else {
        const [k, g] = [U.read(st.stiffness, "transStiffness", true), U.read(st.opening, "distance", true)];
        if (k === null || g === null) return useStore.getState().notify(t("err.linkLawStiffness", { dir: d }), "error");
        nonlinear[d] = { law: st.kind, stiffness: k, opening: g };
      }
    }
    prop.nonlinear = nonlinear;
    if (runCommand("linkProperty.set", { oldId: selected, property: prop })) {
      setSelected(name.trim());
      setDirty(false);
    }
  };

  const users = selected ? model.links.filter((l) => l.property === selected).length : 0;
  const anyLaw = LINK_DIRS.some((d) => kinds[d] !== "fixed" && laws[d].kind !== "none");
  const curDeformQ = linkDeformQuantity(lawDir);
  const curForceQ = linkForceQuantity(lawDir);
  const isRot = !lawDir.startsWith("U");
  const setPoint = (i: number, patch: Partial<{ d: string; f: string }>) =>
    updateCurLaw({ points: curLaw.points.map((r, k) => (k === i ? { ...r, ...patch } : r)) });

  const preview = curLaw.points.flatMap((r) => {
    const d = Number(r.d);
    const f = Number(r.f);
    return r.d.trim() && r.f.trim() && Number.isFinite(d) && Number.isFinite(f) ? [[d, f] as [number, number]] : [];
  });

  const lawSelectLabel = lawDir === "U1" ? t("lk.law") : t("df.lkLawCol");

  return (
    <Dialog title={t("lk.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("lk.list")} items={ids} selected={selected} onSelect={pick} />
        <div className="define-form">
          <h4>{selected ? t("lk.one", { id: selected }) : t("lk.new")}</h4>
          {selected && <p>{tn("lk.used", users)}</p>}
          <NumberField label={t("dlg.name")} value={name} onChange={(v) => { setName(v); setDirty(true); }} width={140} />
          <table className="data combo-rows">
            <thead>
              <tr>
                <th>{t("lk.dir")}</th>
                <th>{t("lk.kind")}</th>
                <th>{anyLaw ? t("lk.stiffnessLinear") : t("lk.stiffness")}</th>
                <th>{t("df.lkLawCol")}</th>
              </tr>
            </thead>
            <tbody>
              {LINK_DIRS.map((d) => (
                <tr key={d}>
                  <td>{d}</td>
                  <td>
                    <select aria-label={`${d} ${t("lk.kind")}`} value={kinds[d]} onChange={(e) => { setKinds({ ...kinds, [d]: e.target.value as DirKind }); setDirty(true); }}>
                      <option value="free">{t("lk.free")}</option>
                      <option value="fixed">{t("lk.fixed")}</option>
                      <option value="spring">{t("lk.spring")}</option>
                    </select>
                  </td>
                  <td>
                    <input aria-label={`${d} ${t("lk.stiffness")}`} value={values[d]} disabled={kinds[d] !== "spring"} onChange={(e) => { setValues({ ...values, [d]: e.target.value }); setDirty(true); }} style={{ width: 90 }} />{" "}
                    {U.label(quantity(d))}
                  </td>
                  <td>{kinds[d] === "fixed" ? "—" : t(LAW_LABELS[laws[d].kind])}</td>
                </tr>
              ))}
            </tbody>
          </table>

          <label className="row">
            <span>{t("df.lkLawDir")}</span>
            <select aria-label={t("df.lkLawDir")} value={lawDir} onChange={(e) => setLawDir(e.target.value as LinkDir)}>
              {LINK_DIRS.map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))}
            </select>
          </label>

          <label className="row">
            <span>{lawSelectLabel}</span>
            <select
              aria-label={lawSelectLabel}
              value={curLaw.kind}
              disabled={kinds[lawDir] === "fixed"}
              onChange={(e) => changeLawKind(e.target.value as LawKind)}
            >
              <option value="none">{lawDir === "U1" ? t("lk.lawNone") : t("df.lkNone")}</option>
              <option value="gap" disabled={lawDir !== "U1"} title={lawDir !== "U1" ? t("df.lkU1Only") : undefined}>
                {t("lk.gap")}
              </option>
              <option value="hook" disabled={lawDir !== "U1"} title={lawDir !== "U1" ? t("df.lkU1Only") : undefined}>
                {t("lk.hook")}
              </option>
              <option value="multilinear" disabled={lawDir !== "U1"} title={lawDir !== "U1" ? t("df.lkU1Only") : undefined}>
                {t("lk.multilinear")}
              </option>
              <option value="plastic">{t("df.lkPlastic")}</option>
            </select>
          </label>

          {curLaw.kind === "multilinear" && (
            <div className="law-points">
              <table className="data combo-rows">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>{t("lk.pointDeformation")} ({U.label("displacement")})</th>
                    <th>{t("lk.pointForce")} ({U.label("force")})</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {curLaw.points.map((r, i) => (
                    <tr key={i}>
                      <td>{i + 1}</td>
                      <td>
                        <input aria-label={t("lk.pointDeformationN", { n: i + 1 })} value={r.d} onChange={(e) => setPoint(i, { d: e.target.value })} style={{ width: 80 }} />
                      </td>
                      <td>
                        <input aria-label={t("lk.pointForceN", { n: i + 1 })} value={r.f} onChange={(e) => setPoint(i, { f: e.target.value })} style={{ width: 80 }} />
                      </td>
                      <td>
                        <button aria-label={t("lk.pointDelete", { n: i + 1 })} disabled={curLaw.points.length <= 2} onClick={() => updateCurLaw({ points: curLaw.points.filter((_, k) => k !== i) })}>
                          {t("dlg.delete")}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <button onClick={() => updateCurLaw({ points: [...curLaw.points, { d: "", f: "" }] })}>{t("lk.pointAdd")}</button>
              <PlotPanel label={t("lk.lawCurve")} x={`U1 (${U.label("displacement")})`} y={`P (${U.label("force")})`} curves={[{ label: "U1", points: preview }]} marks={preview.map((_, i) => i)} width={360} height={200} />
              <p className="hint">{t("lk.multilinearHint")}</p>
            </div>
          )}

          {curLaw.kind === "plastic" && (
            <div className="law-points">
              <label className="row">
                <span>{t("df.lkHysteresis")}</span>
                <select aria-label={t("df.lkHysteresis")} value={curLaw.hysteresis} onChange={(e) => updateCurLaw({ hysteresis: e.target.value as Hysteresis })}>
                  {HYSTERESIS_OPTIONS.map(([k, label]) => (
                    <option key={k} value={k}>
                      {t(label)}
                    </option>
                  ))}
                </select>
              </label>

              {curLaw.hysteresis === "pivot" && (
                <>
                  <div className="nl-pivot-grid">
                    <NumberField label={t("df.nlAlpha1")} title={t("df.nlAlpha1Tip")} value={curLaw.pivot.alpha1} onChange={(v) => updateCurLaw({ pivot: { ...curLaw.pivot, alpha1: v } })} width={70} />
                    <NumberField label={t("df.nlAlpha2")} title={t("df.nlAlpha2Tip")} value={curLaw.pivot.alpha2} onChange={(v) => updateCurLaw({ pivot: { ...curLaw.pivot, alpha2: v } })} width={70} />
                    <NumberField label={t("df.nlBeta1")} title={t("df.nlBeta1Tip")} value={curLaw.pivot.beta1} onChange={(v) => updateCurLaw({ pivot: { ...curLaw.pivot, beta1: v } })} width={70} />
                    <NumberField label={t("df.nlBeta2")} title={t("df.nlBeta2Tip")} value={curLaw.pivot.beta2} onChange={(v) => updateCurLaw({ pivot: { ...curLaw.pivot, beta2: v } })} width={70} />
                  </div>
                  <NumberField label={"η"} value="0" onChange={() => {}} disabled width={70} />
                  <p className="hint note">{t("df.nlEtaZero")}</p>
                </>
              )}

              <table className="data combo-rows">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>{isRot ? t("df.lkRotation") : t("lk.pointDeformation")} ({U.label(curDeformQ)})</th>
                    <th>{isRot ? t("df.lkMoment") : t("lk.pointForce")} ({U.label(curForceQ)})</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {curLaw.points.map((r, i) => (
                    <tr key={i}>
                      <td>{i + 1}</td>
                      <td>
                        <input aria-label={t("lk.pointDeformationN", { n: i + 1 })} value={r.d} onChange={(e) => setPoint(i, { d: e.target.value })} style={{ width: 80 }} />
                      </td>
                      <td>
                        <input aria-label={t("lk.pointForceN", { n: i + 1 })} value={r.f} onChange={(e) => setPoint(i, { f: e.target.value })} style={{ width: 80 }} />
                      </td>
                      <td>
                        <button aria-label={t("lk.pointDelete", { n: i + 1 })} disabled={curLaw.points.length <= 3} onClick={() => updateCurLaw({ points: curLaw.points.filter((_, k) => k !== i) })}>
                          {t("dlg.delete")}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <button type="button" onClick={() => updateCurLaw({ points: [...curLaw.points, { d: "", f: "" }] })}>
                {t("lk.pointAdd")}
              </button>

              <PlotPanel
                label={t("lk.lawCurve")}
                x={`${lawDir} (${U.label(curDeformQ)})`}
                y={`${isRot ? t("df.lkMoment") : t("lk.pointForce")} (${U.label(curForceQ)})`}
                curves={[{ label: lawDir, points: preview }]}
                marks={preview.map((_, i) => i)}
                width={360}
                height={200}
              />

              <div className="row">
                <span>{t("df.lkLimits")}</span>
              </div>
              {limitStates.length > 0 ? (
                <table className="nl-table" aria-label={t("df.lkLimits")}>
                  <thead>
                    <tr>
                      <th>{t("df.nlLimitState")}</th>
                      <th>{t("df.lkLimit")} ({U.label(curDeformQ)})</th>
                    </tr>
                  </thead>
                  <tbody>
                    {limitStates.map((ls) => (
                      <tr key={ls.id}>
                        <td>{ls.id}</td>
                        <td>
                          <input
                            aria-label={`${ls.id} ${t("df.lkLimit")}`}
                            value={curLaw.limits[ls.id] ?? ""}
                            onChange={(e) => updateCurLaw({ limits: { ...curLaw.limits, [ls.id]: e.target.value } })}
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
                        <th>{t("df.lkLimit")} ({U.label(curDeformQ)})</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        <td>—</td>
                        <td>
                          <input disabled value="" />
                        </td>
                      </tr>
                    </tbody>
                  </table>
                  <p className="hint note">{t("df.nlNoLimitStates")}</p>
                </>
              )}
              <p className="hint">{t("df.lkPlasticHint")}</p>
            </div>
          )}

          {(curLaw.kind === "gap" || curLaw.kind === "hook") && (
            <div className="row">
              <NumberField label={t("lk.lawStiffness")} value={curLaw.stiffness} onChange={(v) => updateCurLaw({ stiffness: v })} unit={U.label("transStiffness")} width={90} />
              <NumberField label={t("lk.opening")} value={curLaw.opening} onChange={(v) => updateCurLaw({ opening: v })} unit={U.label("distance")} width={80} />
            </div>
          )}
          {curLaw.kind !== "none" && kinds[lawDir] === "fixed" && <p className="hint note">{t("lk.lawFixed")}</p>}
          {(curLaw.kind === "gap" || curLaw.kind === "hook") && <p className="hint">{t("lk.lawHint")}</p>}
          <NumberField label={t("lk.dj2")} value={dj[0]} onChange={(v) => { setDj([v, dj[1]]); setDirty(true); }} unit={U.label("distance")} width={80} />
          <NumberField label={t("lk.dj3")} value={dj[1]} onChange={(v) => { setDj([dj[0], v]); setDirty(true); }} unit={U.label("distance")} width={80} />
          <div className="buttons">
            <button className="primary" onClick={save}>
              {t(selected ? "dlg.apply" : "dlg.add")}
            </button>
            {selected && <button onClick={() => runCommand("linkProperty.delete", { id: selected }) && pick(null)}>{t("dlg.delete")}</button>}
          </div>
          <p className="hint">{t("lk.hint")}</p>
        </div>
      </div>
    </Dialog>
  );
}
