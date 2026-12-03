// The lists beside the Plan and Elevation toolbar buttons: a plan at a story (top down), or an elevation at a grid
// line, X-Z (lines of constant Y) or Y-Z (lines of constant X) by a switch.

import { useEffect, useRef, useState } from "react";

import { t } from "../i18n";
import { planLevels } from "../model/grid";
import { gridOf } from "../model/ops";
import { useStore, type ViewKind } from "../state/store";
import { useUnits } from "../units/useUnits";
import { setViewKind } from "./commands";

const SAME = 1e-6;

/** The list's rows: a name, the coordinate it is at, and the view it opens. */
function rowsOf(kind: "plan" | "elev-xz" | "elev-yz") {
  const g = gridOf(useStore.getState().model);
  if (kind === "plan") return [...planLevels(g)].reverse().map((s) => ({ name: s.plane ? `${s.label} (${t("vl.plane")})` : s.label, at: s.z, axis: "Z" }));
  if (kind === "elev-xz") return g.y.map((l) => ({ name: l.label, at: l.coord, axis: "Y" }));
  return g.x.map((l) => ({ name: l.label, at: l.coord, axis: "X" }));
}

/** The popup list under a toolbar button (`anchor`): Esc, a click outside or a choice closes it. */
export function ViewList({ which, anchor, onClose }: { which: "plan" | "elevation"; anchor: DOMRect; onClose(): void }) {
  const view = useStore((s) => s.view);
  useStore((s) => s.model);
  const U = useUnits();
  const [dir, setDir] = useState<"elev-xz" | "elev-yz">(view.kind === "elev-yz" ? "elev-yz" : "elev-xz");
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const away = (e: Event) => {
      if (!ref.current?.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("mousedown", away, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", away, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [onClose]);
  const kind: ViewKind = which === "plan" ? "plan" : dir;
  const rows = rowsOf(kind as "plan" | "elev-xz" | "elev-yz");
  const choose = (at: number) => {
    useStore.getState().setView({ kind, at });
    onClose();
  };
  return (
    <div
      ref={ref}
      className="menu-items context-menu view-list"
      role="menu"
      aria-label={t(which === "plan" ? "vl.plans" : "vl.elevations")}
      style={{ left: anchor.left, top: anchor.bottom + 2 }}
    >
      {which === "elevation" && (
        <div className="view-list-switch" role="radiogroup" aria-label={t("vl.direction")}>
          {(["elev-xz", "elev-yz"] as const).map((d) => (
            <label key={d}>
              <input
                type="radio"
                name="elev-dir"
                checked={dir === d}
                readOnly
                onClick={() => {
                  setDir(d);
                  // The switch also turns the view that way, as View > Elevation X-Z / Y-Z does.
                  setViewKind(d);
                }}
              />{" "}
              {t(d === "elev-xz" ? "vl.xz" : "vl.yz")}
            </label>
          ))}
        </div>
      )}
      {rows.length === 0 && <p className="hint note">{t(which === "plan" ? "vl.noStories" : "vl.noLines")}</p>}
      {rows.map((r) => {
        const current = view.kind === kind && Math.abs(view.at - r.at) < SAME;
        return (
          <button key={`${r.name}@${r.at}`} role="menuitemradio" aria-checked={current} className="menu-item" onClick={() => choose(r.at)}>
            <span className="check">{current ? "✓" : ""}</span>
            <span className="label">{r.name}</span>
            <span className="shortcut">
              {r.axis} = {U.fmt(r.at, "distance")} {U.label("distance")}
            </span>
          </button>
        );
      })}
    </div>
  );
}
