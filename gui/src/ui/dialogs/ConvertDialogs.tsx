// File > Import and File > Export of text models: the report window (the import's model opens only from it) and the
// export's choice of format and stories.

import { useState } from "react";
import { exportText, openImported } from "../../actions";
import { t } from "../../i18n";
import { backend, textFilter, type ConvertReport, type TextFormat } from "../../ipc/backend";
import { withStories } from "../../model/ops";
import { useConvert } from "../../state/convert";
import { useStore } from "../../state/store";
import { Dialog } from "../Dialog";

const close = () => useStore.getState().openDialog(null);

/** A list of the report's lines under a heading; nothing when there are none. */
function Part(props: { title: string; lines: string[]; open?: boolean }) {
  if (!props.lines.length) return null;
  const list = (
    <ul className="convert-report-list">
      {props.lines.map((l, i) => (
        <li key={i}>{l}</li>
      ))}
    </ul>
  );
  if (props.open === false)
    return (
      <details>
        <summary>{props.title}</summary>
        {list}
      </details>
    );
  return (
    <>
      <h4>{props.title}</h4>
      {list}
    </>
  );
}

type Warning = NonNullable<ConvertReport["warnings"]>[number];
type Ignored = NonNullable<ConvertReport["ignored"]>[number];
type NotWritten = NonNullable<ConvertReport["not_written"]>[number];

/** A converter warning item in words (shown first, before other report sections). */
export const warningLine = (w: Warning) => `${w.what} (${w.count}×) - ${t("rp.effect")}: ${w.effect}`;

/** An ignored item in words (the rule's key stays in the saved report). */
export const ignoredLine = (g: Ignored) => `${g.reason} (${g.count}×)`;

/** A not-written item in words where the converter gives them. */
export const notWrittenLine = (n: NotWritten) => `${n.words || n.what} (${n.count}×) - ${n.reason}`;

/** The converter's report: warnings first, then what was left out, then checks and notes, the rest folded. */
export function ReportView(props: { report: ConvertReport; source: boolean }) {
  const r = props.report;
  const more = (xs?: string[]) => (xs?.length ? `: ${xs.slice(0, 20).join(", ")}${xs.length > 20 ? ", …" : ""}` : "");
  const warnings = (r.warnings ?? []).map(warningLine);
  const unknown = (r.unknown ?? []).map((u) => `${t("rp.line", { n: u.line })}: ${[u.section, u.keyword, u.key, u.value].filter(Boolean).join(" ")} (${u.what}) - ${u.effect}${u.count > 1 ? ` (${u.count}×)` : ""}`);
  const notConverted = (r.not_converted ?? []).map(
    (n) =>
      `${n.what} (${n.count}×) - ${t("rp.effect")}: ${n.effect}` +
      (n.objects?.length ? `; ${t("rp.objects")}${more(n.objects)}` : "") +
      (n.cases?.length ? `; ${t("rp.cases")}${more(n.cases)}` : "") +
      (n.combos?.length ? `; ${t("rp.combos")}${more(n.combos)}` : ""),
  );
  const notWritten = (r.not_written ?? []).map(notWrittenLine);
  const checks = (r.checks ?? []).map((c) => `${c.name}: ${c.source} / ${c.osab} (${c.verdict})`);
  const ignored = (r.ignored ?? []).map(ignoredLine);
  const converted = Object.entries(r.converted ?? {}).map(([k, n]) => `${k}: ${n}`);
  const clean = !warnings.length && !unknown.length && !notConverted.length && !notWritten.length;
  return (
    <div className="convert-report">
      {props.source && <p>{t("rp.source", { format: r.source.program || r.source.format, version: r.source.version, units: r.source.units.join(" ") })}</p>}
      {clean && <p>{t("rp.clean")}</p>}
      <Part title={t("rp.warnings")} lines={warnings} />
      <Part title={t("rp.unknown")} lines={unknown} />
      <Part title={t("rp.notConverted")} lines={notConverted} />
      <Part title={t("rp.notWritten")} lines={notWritten} />
      <Part title={t("rp.checks")} lines={checks} />
      <Part title={t("rp.notes")} lines={r.notes ?? []} />
      <Part title={t("rp.ignored")} lines={ignored} open={false} />
      <Part title={t("rp.converted")} lines={converted} open={false} />
    </div>
  );
}

/** Saves the report as JSON next to where the user chooses (the browser downloads it). */
function saveReport(name: string, report: ConvertReport, title: string) {
  const data = new TextEncoder().encode(JSON.stringify(report, null, 2) + "\n");
  void backend.saveFile(`${name.replace(/\.[^.]*$/, "")}.report.json`, data, { name: title, extensions: ["json"] });
}

export function ImportReportDialog() {
  const f = useConvert((s) => s.imported);
  if (!f) return null;
  return (
    <Dialog
      title={`${t("rp.titleImport")}: ${f.name}`}
      wide
      onClose={close}
      buttons={
        <>
          <button onClick={() => saveReport(f.name, f.report, t("rp.titleImport"))}>{t("rp.saveReport")}</button>
          <button onClick={close}>{t("rp.close")}</button>
          <button className="primary" onClick={openImported}>
            {t("rp.openModel")}
          </button>
        </>
      }
    >
      <ReportView report={f.report} source />
    </Dialog>
  );
}

export function ExportReportDialog() {
  const e = useConvert((s) => s.exported);
  if (!e) return null;
  return (
    <Dialog
      title={`${t("rp.titleExport")}: ${e.name}`}
      wide
      onClose={close}
      buttons={
        <>
          <button onClick={() => saveReport(e.name, e.report, t("rp.titleExport"))}>{t("rp.saveReport")}</button>
          <button className="primary" onClick={close}>
            {t("rp.close")}
          </button>
        </>
      }
    >
      <ReportView report={e.report} source={false} />
    </Dialog>
  );
}

/** File > Export: the format, and for the slab format the stories to write (all checked). */
export function ExportTextDialog() {
  const model = useStore((s) => s.model);
  const stories = (withStories(model).stories ?? []).map((s) => String(s.id));
  const [format, setFormat] = useState<TextFormat>("etabs");
  const [chosen, setChosen] = useState<string[]>(stories);
  const toggle = (id: string) => setChosen((c) => (c.includes(id) ? c.filter((x) => x !== id) : [...c, id]));
  const slab = format === "safe";
  const run = () => {
    close();
    // Every story chosen: none named (the converter writes them all).
    void exportText(format, slab && chosen.length < stories.length ? stories.filter((s) => chosen.includes(s)) : []);
  };
  return (
    <Dialog
      title={t("xp.title")}
      onClose={close}
      buttons={
        <>
          <button onClick={close}>{t("dlg.cancel")}</button>
          <button className="primary" disabled={slab && stories.length > 0 && chosen.length === 0} onClick={run}>
            {t("xp.write")}
          </button>
        </>
      }
    >
      <fieldset>
        <legend>{t("xp.format")}</legend>
        {(["etabs", "safe"] as const).map((f) => (
          <label key={f}>
            <input type="radio" name="export-format" checked={format === f} onChange={() => setFormat(f)} />
            {textFilter(f).name}
          </label>
        ))}
      </fieldset>
      {slab && stories.length > 0 && (
        <fieldset>
          <legend>{t("xp.stories")}</legend>
          {stories.map((id) => (
            <label key={id}>
              <input type="checkbox" checked={chosen.includes(id)} onChange={() => toggle(id)} />
              {id}
            </label>
          ))}
        </fieldset>
      )}
    </Dialog>
  );
}
