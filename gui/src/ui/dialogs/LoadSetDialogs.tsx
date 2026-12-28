// Define > Area Load Sets (named downward pressures by load pattern) and Assign > Area Assignments > Area Load Set.

import { useState } from "react";

import { t, tn } from "../../i18n";
import { assignLoadSet, deleteLoadSet, upsertLoadSet } from "../../model/loadSets";
import type { ShellLoadSet } from "../../model/types";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog } from "../Dialog";
import { ListPicker, initialItem } from "./DefineDialogs";

const close = () => useStore.getState().openDialog(null);

export function LoadSetsDialog() {
  const stored = useStore((s) => s.model.shell_load_sets);
  const sets = stored ?? [];
  const [selected, setSelected] = useState<string | null>(() => initialItem(sets));
  const current = sets.find((s) => s.id === selected);
  return (
    <Dialog title={t("ls.title")} wide buttons={<button onClick={close}>{t("dlg.close")}</button>}>
      <div className="define-layout">
        <ListPicker label={t("ls.list")} items={sets.map((s) => s.id)} selected={selected} onSelect={setSelected} />
        <LoadSetForm key={selected ?? "(new)"} set={current} onSaved={setSelected} />
      </div>
    </Dialog>
  );
}

interface Row {
  pattern: string;
  q: string;
}

function LoadSetForm({ set, onSaved }: { set?: ShellLoadSet; onSaved(id: string | null): void }) {
  const model = useStore((s) => s.model);
  const U = useUnits();
  const first = model.load_patterns[0]?.id ?? "";
  const [id, setId] = useState(set?.id ?? "");
  const [rows, setRows] = useState<Row[]>(() => (set ? set.loads.map((l) => ({ pattern: l.pattern, q: U.show(l.q, "forcePerArea") })) : first ? [{ pattern: first, q: "" }] : []));
  const [error, setError] = useState("");
  const users = set ? model.areas.filter((a) => a.load_set === set.id).length : 0;
  const setRow = (i: number, patch: Partial<Row>) => setRows(rows.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  const save = () => {
    const loads: ShellLoadSet["loads"] = [];
    for (const r of rows) {
      const q = U.read(r.q, "forcePerArea", true);
      if (q === null) return setError(t("dlg.enterNumbers"));
      loads.push({ pattern: r.pattern, q });
    }
    if (useStore.getState().edit((m) => upsertLoadSet(m, set?.id ?? null, { id, loads }))) {
      setError("");
      onSaved(id.trim());
    }
  };
  return (
    <div className="define-form combo-form">
      <h4>{set ? t("ls.set", { id: set.id }) : t("ls.new")}</h4>
      <label className="row">
        <span>{t("dlg.name")}</span>
        <input aria-label={t("dlg.name")} value={id} onChange={(e) => setId(e.target.value)} style={{ width: 140 }} />
      </label>
      <table className="data combo-rows">
        <thead>
          <tr>
            <th>{t("lc.pattern")}</th>
            <th>{t("ls.value", { unit: U.label("forcePerArea") })}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                <select aria-label={`${t("lc.pattern")} ${i + 1}`} value={r.pattern} onChange={(e) => setRow(i, { pattern: e.target.value })}>
                  {model.load_patterns.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.id}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <input aria-label={t("ls.valueN", { n: i + 1 })} value={r.q} onChange={(e) => setRow(i, { q: e.target.value })} style={{ width: 90 }} />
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
        <button onClick={() => setRows([...rows, { pattern: first, q: "" }])} disabled={!first}>
          {t("df.comboAddRow")}
        </button>
      </div>
      <p className="hint">{t("ls.hint")}</p>
      {set && <p className="hint note">{tn("ls.users", users, { n: users })}</p>}
      {error && <p className="error">{error}</p>}
      <div className="buttons">
        <button className="primary" onClick={save}>
          {set ? t("dlg.apply") : t("dlg.add")}
        </button>
        {set && (
          <button
            onClick={() => {
              if (useStore.getState().edit((m) => deleteLoadSet(m, set.id))) onSaved(null);
            }}
          >
            {t("dlg.delete")}
          </button>
        )}
      </div>
    </div>
  );
}

/** Assign > Shell Load Set: the selected areas get a load set, or none. */
export function AssignLoadSetDialog() {
  const model = useStore((s) => s.model);
  const areas = useStore((s) => s.selection.areas);
  const sets = model.shell_load_sets ?? [];
  const own = new Set(areas.map((id) => model.areas.find((a) => a.id === id)?.load_set ?? ""));
  const [value, setValue] = useState(own.size === 1 ? [...own][0] : (sets[0]?.id ?? ""));
  const apply = (ok: boolean) => {
    if (useStore.getState().edit((m) => assignLoadSet(m, areas, value || null)) && ok) close();
  };
  return (
    <Dialog
      title={tn("ls.assignTitle", areas.length, { n: areas.length })}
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
      <label className="row">
        <span>{t("ls.assignLabel")}</span>
        <select aria-label={t("ls.assignLabel")} value={value} onChange={(e) => setValue(e.target.value)}>
          <option value="">{t("prop.none")}</option>
          {sets.map((s) => (
            <option key={s.id} value={s.id}>
              {s.id}
            </option>
          ))}
        </select>
      </label>
      {!sets.length && <p className="hint note">{t("ls.noSets")}</p>}
      <p className="hint">{t("ls.assignHint")}</p>
    </Dialog>
  );
}
