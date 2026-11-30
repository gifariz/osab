// Edit > Divide Frames.

import { useState } from "react";

import { t, tn } from "../../i18n";
import { divideFrames, type DivideFramesSpec } from "../../model/frameEdit";
import type { Id } from "../../model/types";
import { useStore } from "../../state/store";
import { Dialog, NumberField } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

type DivideKind = DivideFramesSpec["kind"];

/**
 * Edit > Divide Frames: the selected frames into n frames of equal length, at the selected joints and where the
 * selected frames meet or cross, or where they cross the visible grid lines.
 */
export function DivideFramesDialog() {
  const sel = useStore((s) => s.selection);
  const [kind, setKind] = useState<DivideKind>("count");
  const [n, setN] = useState("2");
  const [error, setError] = useState("");
  const apply = (ok: boolean) => {
    let spec: DivideFramesSpec;
    if (kind === "count") {
      const v = Number(n);
      if (!Number.isInteger(v) || v < 2 || v > 100) return setError(t("df.countError"));
      spec = { kind, n: v };
    } else if (kind === "crossings") spec = { kind, frames: sel.frames, nodes: sel.nodes };
    else spec = { kind };
    let made: Id[] = [];
    let divided = 0;
    let skipped: Id[] = [];
    let trusses: Id[] = [];
    const done = useStore.getState().edit((m) => {
      const r = divideFrames(m, sel.frames, spec);
      made = r.ids;
      divided = r.divided;
      skipped = r.skipped;
      trusses = r.trusses;
      return divided ? r.model : m;
    });
    if (!done) return;
    const whole = trusses.length ? tn("df.trusses", trusses.length) : "";
    if (!divided) {
      const none = skipped.length ? t("df.noneSkipped", { n: skipped.length }) : whole ? t("df.noneDivided") : t("df.none");
      return setError([none, whole].filter(Boolean).join(" "));
    }
    setError("");
    useStore.getState().select(
      made.map((id) => ({ kind: "frame" as const, id })),
      "replace",
    );
    useStore.getState().notify(
      [tn("df.done", divided), skipped.length ? t("df.skipped", { n: skipped.length }) : "", whole].filter(Boolean).join(" "),
    );
    if (ok) close();
  };
  const radio = (k: DivideKind, label: Parameters<typeof t>[0]) => (
    <label className="check">
      <input type="radio" name="divide-frames-kind" checked={kind === k} onChange={() => setKind(k)} /> {t(label)}
    </label>
  );
  return (
    <Dialog
      title={tn("df.title", sel.frames.length)}
      buttons={
        <>
          <button className="primary" onClick={() => apply(true)}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dv.close")}</button>
          <button onClick={() => apply(false)}>{t("dlg.apply")}</button>
        </>
      }
    >
      <div className="divide-options">
        <div className="row">
          {radio("count", "df.count")}
          <NumberField label={t("df.n")} value={n} onChange={setN} width={60} disabled={kind !== "count"} />
        </div>
        {radio("crossings", "df.crossings")}
        {radio("grid", "df.grid")}
      </div>
      <p className="hint">{t("df.hint")}</p>
      {error && <p className="error">{error}</p>}
    </Dialog>
  );
}
