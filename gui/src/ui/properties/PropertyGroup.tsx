import { useState, type ReactNode } from "react";

import { t } from "../../i18n";
import { EditControl } from "./EditControl";
import type { Prop, PropGroup } from "./rows";

function MoreButton({ label, run }: { label: string; run: () => void }) {
  return (
    <button className="prop-more" aria-label={t("prop.edit", { name: label })} title={t("prop.edit", { name: label })} onClick={run}>
      …
    </button>
  );
}

function PropRow({ p }: { p: Prop }) {
  const [open, setOpen] = useState(false);
  const key = (
    <span className="prop-k" title={p.title}>
      {p.rows && (
        <span className="prop-arrow" aria-hidden="true">
          {p.rows.length ? (open ? "▾" : "▸") : ""}
        </span>
      )}
      {p.label}
    </span>
  );
  const value: ReactNode = p.edit ? <EditControl e={p.edit} label={p.title ?? p.label} /> : <span className="prop-v">{p.value}</span>;
  const more = p.more && <MoreButton label={p.title ?? p.label} run={p.more} />;
  if (!p.rows) {
    return (
      <div className="prop-row">
        {key}
        <span className="prop-cell">
          {value}
          {more}
        </span>
      </div>
    );
  }
  const empty = p.rows.length === 0;
  return (
    <div className="prop-group">
      <div className="prop-row">
        <button className="prop-toggle" aria-expanded={open} disabled={empty} onClick={() => setOpen(!open)}>
          {key}
          <span className="prop-v">{p.value}</span>
        </button>
        {more}
      </div>
      {open && (
        <div className="prop-sub">
          {p.rows.map((r) => (
            <PropRow key={r.label} p={r} />
          ))}
        </div>
      )}
    </div>
  );
}

// Groups closed by the user stay closed for the next object.
const closedGroups = new Set<string>();

export function Group({ g }: { g: PropGroup }) {
  const [open, setOpenState] = useState(!closedGroups.has(g.key));
  const setOpen = (v: boolean) => {
    if (v) closedGroups.delete(g.key);
    else closedGroups.add(g.key);
    setOpenState(v);
  };
  return (
    <div className="prop-section">
      <div className="prop-section-head">
        <button className="prop-section-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span className="prop-arrow" aria-hidden="true">
            {open ? "▾" : "▸"}
          </span>
          {g.label}
        </button>
        {g.more && <MoreButton label={g.label} run={g.more} />}
      </div>
      {open && (
        <div className="prop-section-body">
          {g.rows.map((p) => (
            <PropRow key={p.label} p={p} />
          ))}
        </div>
      )}
    </div>
  );
}
