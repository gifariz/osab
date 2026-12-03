// Define > Link Properties: linear link properties, each direction fixed, a spring or free.

import { useState } from "react";

import { t, tn } from "../../i18n";
import { deleteLinkProperty, upsertLinkProperty } from "../../model/ops";
import { LINK_DIRS, type Id, type LinkDir, type LinkProperty } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import type { Quantity } from "../../units/units";
import { useWindowItem, Dialog, NumberField } from "../Dialog";
import { ListPicker } from "./DefineDialogs";

const close = () => useStore.getState().openDialog(null);

type DirKind = "free" | "fixed" | "spring";

/** The unit of a direction's stiffness. */
const quantity = (d: LinkDir): Quantity => (d.startsWith("U") ? "transStiffness" : "rotStiffness");

export function LinkPropertiesDialog() {
  const model = useStore((s) => s.model);
  const edit = useStore((s) => s.edit);
  const U = useUnits();
  const list = model.link_properties ?? [];
  const ids = list.map((p) => p.id);
  const item = useWindowItem();
  const [selected, setSelected] = useState<Id | null>(item && ids.includes(item) ? item : (ids[0] ?? null));
  const kindsOf = (p?: LinkProperty) => Object.fromEntries(LINK_DIRS.map((d) => [d, p?.fixed?.includes(d) ? "fixed" : p?.stiffness?.[d] !== undefined ? "spring" : "free"])) as Record<LinkDir, DirKind>;
  const valuesOf = (p?: LinkProperty) => Object.fromEntries(LINK_DIRS.map((d) => [d, U.show(p?.stiffness?.[d] ?? 0, quantity(d))])) as Record<LinkDir, string>;
  const current = list.find((p) => p.id === selected);
  const [name, setName] = useState(current?.id ?? "");
  const [kinds, setKinds] = useState(() => kindsOf(current));
  const [values, setValues] = useState(() => valuesOf(current));
  const [dj, setDj] = useState(() => [U.show(current?.dj2 ?? 0, "distance"), U.show(current?.dj3 ?? 0, "distance")]);
  const pick = (id: Id | null) => {
    setSelected(id);
    const p = list.find((x) => x.id === id);
    setName(p?.id ?? "");
    setKinds(kindsOf(p));
    setValues(valuesOf(p));
    setDj([U.show(p?.dj2 ?? 0, "distance"), U.show(p?.dj3 ?? 0, "distance")]);
  };
  const save = () => {
    const prop: LinkProperty = { id: name, fixed: LINK_DIRS.filter((d) => kinds[d] === "fixed"), stiffness: {} };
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
    if (edit((m) => upsertLinkProperty(m, selected, prop))) setSelected(name.trim());
  };
  const users = selected ? model.links.filter((l) => l.property === selected).length : 0;
  return (
    <Dialog title={t("lk.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("lk.list")} items={ids} selected={selected} onSelect={pick} />
        <div className="define-form">
          <h4>{selected ? t("lk.one", { id: selected }) : t("lk.new")}</h4>
          {selected && <p>{tn("lk.used", users)}</p>}
          <NumberField label={t("dlg.name")} value={name} onChange={setName} width={140} />
          <table className="data combo-rows">
            <thead>
              <tr>
                <th>{t("lk.dir")}</th>
                <th>{t("lk.kind")}</th>
                <th>{t("lk.stiffness")}</th>
              </tr>
            </thead>
            <tbody>
              {LINK_DIRS.map((d) => (
                <tr key={d}>
                  <td>{d}</td>
                  <td>
                    <select aria-label={`${d} ${t("lk.kind")}`} value={kinds[d]} onChange={(e) => setKinds({ ...kinds, [d]: e.target.value as DirKind })}>
                      <option value="free">{t("lk.free")}</option>
                      <option value="fixed">{t("lk.fixed")}</option>
                      <option value="spring">{t("lk.spring")}</option>
                    </select>
                  </td>
                  <td>
                    <input aria-label={`${d} ${t("lk.stiffness")}`} value={values[d]} disabled={kinds[d] !== "spring"} onChange={(e) => setValues({ ...values, [d]: e.target.value })} style={{ width: 90 }} />{" "}
                    {U.label(quantity(d))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <NumberField label={t("lk.dj2")} value={dj[0]} onChange={(v) => setDj([v, dj[1]])} unit={U.label("distance")} width={80} />
          <NumberField label={t("lk.dj3")} value={dj[1]} onChange={(v) => setDj([dj[0], v])} unit={U.label("distance")} width={80} />
          <div className="buttons">
            <button className="primary" onClick={save}>
              {t(selected ? "dlg.apply" : "dlg.add")}
            </button>
            {selected && <button onClick={() => edit((m) => deleteLinkProperty(m, selected)) && pick(null)}>{t("dlg.delete")}</button>}
          </div>
          <p className="hint">{t("lk.hint")}</p>
        </div>
      </div>
    </Dialog>
  );
}
