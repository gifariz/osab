// Display > Tables. First the tables are chosen in a tree (model definition, analysis results) with the
// load patterns and the load cases / combinations they show; only on OK are they built, and only then are
// the chosen cases' values fetched (results on demand). The table viewer sorts and filters by column, draws
// only the rows in view of a long table, and copies what it shows as CSV.

import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { loadAcceptance } from "../../actions";
import { notRunStoppedReason } from "../../model/caseStatus";
import { t, type Key } from "../../i18n";
import { backend } from "../../ipc/backend";
import { useGeneratedHinges } from "../../ipc/hingeLibraryCache";
import { hasKind, kindsOfCase, withKind } from "../../ipc/resultCases";
import type { CaseResult, Id, StepTable } from "../../model/types";
import { resultKey, resultLabel } from "../../scene/buildResultsScene";
import { acceptanceFingerprint } from "../../state/slices/results";
import { labelWithStatus } from "../caseStatus";
import { useStepTables } from "../stepTables";
import { useStore } from "../../state/store";
import { useUnits } from "../../units/useUnits";
import { Dialog } from "../Dialog";
import { getTableDef } from "../../model/tables/registry";
import { ImportExcelPanel } from "../tables/ImportExcelPanel";
import { TableEditor } from "../tables/TableEditor";
import { readOnlyReason } from "../tables/readOnlyReason";
import { viewRows, type Cell, type SortBy } from "../tables/grid";
import { workbook } from "../tables/xlsx";
import { MAX_IMPORT_BYTES, exportEditableSheet } from "../tables/xlsxImport";
import { readWorkbook, type ReadSheet } from "../tables/xlsxRead";
import { PATTERN_TABLES, TABLE_ENVELOPE_KIND, TABLE_KINDS, TABLE_LABEL, TABLE_TREE, VALUE_TABLES, CASE_TABLES, buildAcceptanceTables, buildTable, hasTable, type TableData, type TableGroup, type TableId } from "../tables/tableData";

const num = (v: number) => (v === 0 ? "0" : Number(v.toPrecision(6)).toString());

/** What was chosen last (this session): tables, load patterns and cases (null: all of them). */
interface Choice {
  tables: TableId[];
  patterns: Id[] | null;
  cases: string[] | null;
}
let remembered: Choice = { tables: [], patterns: null, cases: null };

const close = () => useStore.getState().openDialog(null);

export function TablesDialog() {
  const [choice, setChoice] = useState<Choice | null>(null);
  if (!choice)
    return (
      <ChooseTables
        onOk={(c) => {
          remembered = c;
          setChoice(c);
        }}
      />
    );
  return <TableViewer choice={choice} onChoose={() => setChoice(null)} />;
}

/** The ids of a group's tables that this model and these results have. */
function tablesOf(g: TableGroup, has: (id: TableId) => boolean): TableId[] {
  return g.items.flatMap((it) => (typeof it === "string" ? (has(it) ? [it] : []) : tablesOf(it, has)));
}

/** A tick box that shows "some" (indeterminate) when part of a group is ticked. */
function Tick(props: { label: string; checked: boolean; some?: boolean; title?: string; onChange: (on: boolean) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    if (ref.current) ref.current.indeterminate = !!props.some && !props.checked;
  });
  return (
    <label className="tree-row" title={props.title}>
      <input ref={ref} type="checkbox" aria-label={props.label} checked={props.checked} onChange={(e) => props.onChange(e.target.checked)} /> {props.label}
    </label>
  );
}

function ChooseTables(props: { onOk: (c: Choice) => void }) {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const hingeLibrary = useGeneratedHinges(model);
  const has = (id: TableId) => hasTable(id, model, results, hingeLibrary);
  const all = TABLE_TREE.flatMap((g) => tablesOf(g, has));
  const [tables, setTables] = useState<TableId[]>(() => remembered.tables.filter(has));
  const patternIds = model.load_patterns.map((p) => p.id);
  const caseKeys = (results?.cases ?? []).map(resultKey);
  const [patterns, setPatterns] = useState<Id[]>(() => (remembered.patterns ?? patternIds).filter((id) => patternIds.includes(id)));
  const [cases, setCases] = useState<string[]>(() => (remembered.cases ?? caseKeys).filter((k) => caseKeys.includes(k)));
  const set = (ids: TableId[], on: boolean) => setTables((cur) => (on ? all.filter((id) => cur.includes(id) || ids.includes(id)) : cur.filter((id) => !ids.includes(id))));
  const group = (g: TableGroup, depth: number): ReactNode => {
    const ids = tablesOf(g, has);
    if (!ids.length) return null;
    const ticked = ids.filter((id) => tables.includes(id)).length;
    return (
      <li key={g.label}>
        <Tick label={t(g.label)} checked={ticked === ids.length} some={ticked > 0} onChange={(on) => set(ids, on)} />
        <ul className="tree" style={{ paddingLeft: depth ? 18 : 14 }}>
          {g.items.map((it) =>
            typeof it === "string" ? (
              has(it) && (
                <li key={it}>
                  <Tick label={t(TABLE_LABEL[it])} title={readOnlyReason(it) ?? undefined} checked={tables.includes(it)} onChange={(on) => set([it], on)} />
                </li>
              )
            ) : (
              group(it, depth + 1)
            ),
          )}
        </ul>
      </li>
    );
  };
  const usesPatterns = tables.some((id) => PATTERN_TABLES.includes(id));
  const usesCases = tables.some((id) => CASE_TABLES.includes(id));
  const ok = () =>
    props.onOk({
      tables,
      patterns: patterns.length === patternIds.length ? null : patterns,
      cases: cases.length === caseKeys.length ? null : cases,
    });
  const picker = (label: string, aria: string, options: [string, string][], value: string[], onChange: (v: string[]) => void, enabled: boolean) => (
    <div className="table-filter">
      <div className="row">
        <span>{label}</span>
        <button disabled={!enabled} onClick={() => onChange(options.map(([v]) => v))}>
          {t("tbl.selectAll")}
        </button>
      </div>
      <select
        multiple
        aria-label={aria}
        disabled={!enabled}
        size={Math.min(10, Math.max(4, options.length))}
        value={value}
        onChange={(e) => onChange([...e.target.selectedOptions].map((o) => o.value))}
      >
        {options.map(([v, text]) => (
          <option key={v} value={v}>
            {text}
          </option>
        ))}
      </select>
    </div>
  );
  const stagedIds = useMemo(
    () => (results ? [...new Set(results.cases.filter((c) => c.steps?.coordinate === "stage").map((c) => c.id))] : []),
    [results],
  );
  const stageTablesList = useStepTables(stagedIds.length ? results : null, stagedIds);
  const stageTables = useMemo(() => {
    const map = new Map<Id, StepTable>();
    stagedIds.forEach((id, i) => {
      const tbl = stageTablesList[i];
      if (tbl) map.set(id, tbl);
    });
    return map;
  }, [stagedIds, stageTablesList]);
  return (
    <Dialog
      title={t("tbl.chooseTitle")}
      wide
      buttons={
        <>
          <button className="primary" disabled={!tables.length || (usesCases && !!results && !cases.length)} onClick={ok}>
            {t("dlg.ok")}
          </button>
          <button onClick={close}>{t("dlg.cancel")}</button>
        </>
      }
    >
      <div className="table-chooser">
        <ul className="tree tables-tree" aria-label={t("tbl.treeLabel")}>
          {TABLE_TREE.map((g) => group(g, 0))}
        </ul>
        <div>
          {patternIds.length > 0 &&
            picker(t("tbl.patternsLabel"), t("tbl.patternsSelect"), patternIds.map((id) => [id, id]), patterns, setPatterns, usesPatterns)}
          {results &&
            picker(
              t("tbl.casesLabel"),
              t("tbl.casesSelect"),
              results.cases.map((c) => [resultKey(c), labelWithStatus(model, results, c, stageTables.get(c.id))]),
              cases,
              setCases,
              usesCases,
            )}
          {!results && <p className="hint note">{t("tbl.runFirst")}</p>}
          <p className="hint">{t("tbl.chooseHint")}</p>
        </div>
      </div>
    </Dialog>
  );
}

/** A model file's name without its extension (the default name of an export). */
const baseOf = (name: string) => name.replace(/\.[^.]*$/, "") || "OSAB";

/** Saves an export and says where (or why not). */
async function saveExport(name: string, data: Uint8Array, filter: { name: string; extensions: string[] }) {
  try {
    const saved = await backend.saveFile(name, data, filter);
    if (saved) useStore.getState().notify(t("tbl.exported", { name: saved }));
  } catch (e) {
    useStore.getState().notify(e instanceof Error ? e.message : String(e), "error");
  }
}

/**
 * A table as sheet rows: its name, the column names, their units (a heading "UX (mm)" is the name UX and
 * the unit mm), then the rows with numbers in the units shown.
 */
export function sheetRows(title: string, d: TableData, value: (v: Cell, k: number) => Cell): { rows: Cell[][]; boldRows: number } {
  const split = d.head.map((h) => /^(.*) \(([^()]*)\)$/.exec(h));
  return {
    rows: [[`TABLE: ${title}`], split.map((m, k) => (m ? m[1] : d.head[k])), split.map((m) => (m ? m[2] : "")), ...d.rows.map((r) => r.map(value))],
    boldRows: 3,
  };
}

/** Table rows drawn at once; a longer table draws only the rows in view (rows of this height). */
const ALL_ROWS = 500;
const ROW_HEIGHT = 22;

function TableViewer(props: { choice: Choice; onChoose: () => void }) {
  const model = useStore((s) => s.model);
  const results = useStore((s) => s.results);
  const run = useStore((s) => s.resultsRun);
  const acceptance = useStore((s) => s.acceptance);
  const acceptanceSig = useStore((s) => s.acceptanceSig);
  const acceptanceError = useStore((s) => s.acceptanceError);
  const U = useUnits();
  const hingeLibrary = useGeneratedHinges(model);
  const has = (id: TableId) => hasTable(id, model, results, hingeLibrary);
  const tables = props.choice.tables.filter(has);
  const [table, setTable] = useState<TableId | undefined>(tables[0]);
  const active = table && tables.includes(table) ? table : tables[0];
  const [editingTable, setEditingTable] = useState<TableId | null>(null);
  const [editDirty, setEditDirty] = useState(false);
  const [importState, setImportState] = useState<{ fileName: string; sheets: ReadSheet[] | null; error: string | null } | null>(null);
  const importInputRef = useRef<HTMLInputElement>(null);
  const activeDef = active ? getTableDef(active) : undefined;
  const isEditing = editingTable !== null && editingTable === active && !!activeDef;

  const handleImportFile = async (file: File | undefined) => {
    if (!file) return;
    if (file.size > MAX_IMPORT_BYTES) {
      setImportState({
        fileName: file.name,
        sheets: null,
        error: t("tbl.importTooLarge", {
          size: (file.size / (1024 * 1024)).toFixed(1),
          limit: (MAX_IMPORT_BYTES / (1024 * 1024)).toFixed(0),
        }),
      });
      return;
    }
    const bytes = new Uint8Array(await file.arrayBuffer());
    const res = await readWorkbook(bytes);
    if (!res.ok) {
      setImportState({ fileName: file.name, sheets: null, error: res.error });
    } else {
      setImportState({ fileName: file.name, sheets: res.sheets, error: null });
    }
  };

  const confirmLeaveEdit = async (): Promise<boolean> => {
    if (!isEditing || !editDirty) return true;
    return backend.confirm(t("tbl.discardAsk"), t("tbl.discardTitle"));
  };

  const switchTab = (id: TableId) => {
    if (id === active) return;
    if (isEditing && editDirty) {
      void confirmLeaveEdit().then((ok) => {
        if (!ok) return;
        setEditingTable(null);
        setEditDirty(false);
        setTable(id);
      });
      return;
    }
    setEditingTable(null);
    setEditDirty(false);
    setTable(id);
  };

  const handleChoose = () => {
    if (isEditing && editDirty) {
      void confirmLeaveEdit().then((ok) => {
        if (!ok) return;
        setEditingTable(null);
        setEditDirty(false);
        props.onChoose();
      });
      return;
    }
    setEditingTable(null);
    setEditDirty(false);
    props.onChoose();
  };

  const handleClose = () => {
    if (isEditing && editDirty) {
      void confirmLeaveEdit().then((ok) => {
        if (!ok) return;
        setEditingTable(null);
        setEditDirty(false);
        close();
      });
      return;
    }
    setEditingTable(null);
    setEditDirty(false);
    close();
  };
  const needsAcceptance = tables.includes("acceptance");
  const accFresh = !!acceptance && acceptanceSig === acceptanceFingerprint(model);
  const [accLoading, setAccLoading] = useState(false);
  useEffect(() => {
    if (!needsAcceptance || accFresh || !results) return;
    let cancelled = false;
    setAccLoading(true);
    void loadAcceptance().finally(() => {
      if (!cancelled) setAccLoading(false);
    });
    return () => {
      cancelled = true;
    };
  }, [needsAcceptance, accFresh, results, run, model]);
  // The chosen cases (all when none were chosen), and their values for the tables that need them.
  const heads = useMemo(
    () => (results?.cases ?? []).flatMap((c, i) => (!props.choice.cases || props.choice.cases.includes(resultKey(c)) ? [{ c, i }] : [])),
    [results, props.choice.cases],
  );
  const stagedIds = useMemo(
    () => [...new Set(heads.filter(({ c }) => c.steps?.coordinate === "stage").map(({ c }) => c.id))],
    [heads],
  );
  const stageTablesList = useStepTables(stagedIds.length ? results : null, stagedIds);
  const stageTables = useMemo(() => {
    const map = new Map<Id, StepTable>();
    stagedIds.forEach((id, i) => {
      const tbl = stageTablesList[i];
      if (tbl) map.set(id, tbl);
    });
    return map;
  }, [stagedIds, stageTablesList]);
  // The kinds of results the chosen tables need (each fetched for every chosen case that has it).
  const needKinds = useMemo(() => (results ? [...new Set(tables.flatMap((id) => (TABLE_KINDS[id] ? [TABLE_KINDS[id]!] : [])))] : []), [results, tables.join()]);
  const [values, setValues] = useState<{ run: number; cases: Map<number, CaseResult>; done: number; total: number; stopped: boolean }>({ run, cases: new Map(), done: 0, total: 0, stopped: false });
  const [loadError, setLoadError] = useState("");
  const stopRef = useRef<() => void>(() => undefined);
  useEffect(() => {
    if (!needKinds.length) return;
    let stopped = false;
    // The cases as they are now: loading a case elsewhere changes the results object, not the run.
    const r = useStore.getState().results!;
    const chosen = r.cases.flatMap((c, i) => (!props.choice.cases || props.choice.cases.includes(resultKey(c)) ? [{ c, i }] : []));
    const got = new Map<number, CaseResult>(chosen.map(({ c, i }) => [i, c]));
    const jobs = needKinds.flatMap((kind) => chosen.filter(({ c }) => kindsOfCase(r, c).includes(kind) && !hasKind(c, kind)).map(({ i }) => ({ kind, i })));
    let done = 0;
    setValues({ run, cases: new Map(got), done, total: jobs.length, stopped: false });
    setLoadError("");
    stopRef.current = () => {
      stopped = true;
      void backend.stopResults();
      setValues((v) => ({ ...v, stopped: true }));
    };
    void (async () => {
      for (const kind of needKinds) {
        const want = jobs.filter((j) => j.kind === kind).map((j) => j.i);
        if (!want.length) continue;
        try {
          // Every case's block made first (all cores on the desktop), then read one by one.
          const ready = new Set(await backend.makeResults(want, kind));
          for (const i of want) {
            if (stopped) return;
            if (!ready.has(i)) continue;
            got.set(i, withKind(got.get(i)!, kind, await backend.resultKind(i, kind)));
            done++;
            if (!stopped) setValues({ run, cases: new Map(got), done, total: jobs.length, stopped: false });
          }
        } catch (e) {
          if (!stopped) setLoadError(e instanceof Error ? e.message : String(e));
          return;
        }
      }
    })();
    return () => {
      stopped = true;
    };
  }, [needKinds, run, props.choice.cases]);
  const loaded = values.run === run ? values.cases : new Map<number, CaseResult>();
  // Still reading (until Stop, which shows what came so far).
  const loading = needKinds.length > 0 && values.run === run && !values.stopped && values.done < values.total;
  const build = (id: TableId) =>
    buildTable(id, {
      model,
      results,
      cases: heads.flatMap(({ i }) => (loaded.has(i) ? [loaded.get(i)!] : [])),
      heads: heads.map(({ c }) => c),
      patterns: props.choice.patterns ? new Set(props.choice.patterns) : null,
      U,
      acceptance: accFresh ? acceptance : null,
      hingeLibrary,
      stepTables: stageTables,
    });
  const accTables = useMemo(
    () => (active === "acceptance" && accFresh && acceptance ? buildAcceptanceTables(acceptance, model, U) : null),
    [active, accFresh, acceptance, model, U],
  );
  const data = useMemo<TableData | null>(() => {
    if (!active) return null;
    if (active === "acceptance") return accTables ? accTables.checks : null;
    if (VALUE_TABLES.includes(active) && loading) return null;
    return build(active);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, loading, accTables, model, results, heads, loaded, props.choice.patterns, U, hingeLibrary, stageTables]);
  /** Every chosen table into one workbook, a sheet each (all rows, in the table's order). */
  const exportExcel = async () => {
    const sheets = tables.flatMap((id) => {
      if (id === "acceptance" && accFresh && acceptance) {
        const sub = buildAcceptanceTables(acceptance, model, U);
        return [
          ...(sub.summaryChecks.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceSummary")}`, ...sheetRows(t("tbl.acceptanceSummary"), sub.summaryChecks, (v) => v) }]
            : []),
          { name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceChecks")}`, ...sheetRows(t("tbl.acceptanceChecks"), sub.checks, (v) => v) },
          ...(sub.drifts.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceDrifts")}`, ...sheetRows(t("tbl.acceptanceDrifts"), sub.drifts, (v) => v) }]
            : []),
          ...(sub.driftProfiles.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceDriftProfiles")}`, ...sheetRows(t("tbl.acceptanceDriftProfiles"), sub.driftProfiles, (v) => v) }]
            : []),
          ...(sub.forces.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceForces")}`, ...sheetRows(t("tbl.acceptanceForces"), sub.forces, (v) => v) }]
            : []),
          { name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceComponents")}`, ...sheetRows(t("tbl.acceptanceComponents"), sub.components, (v) => v) },
          ...(sub.bands.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceBands")}`, ...sheetRows(t("tbl.acceptanceBands"), sub.bands, (v) => v) }]
            : []),
          ...(sub.records.rows.length > 0
            ? [{ name: `${t(TABLE_LABEL[id])} - ${t("tbl.acceptanceRecords")}`, ...sheetRows(t("tbl.acceptanceRecords"), sub.records, (v) => v) }]
            : []),
        ];
      }
      const def = getTableDef(id);
      if (def) {
        return [exportEditableSheet(def, t(TABLE_LABEL[id]), model, U)];
      }
      const d = build(id);
      return [{ name: t(TABLE_LABEL[id]), ...sheetRows(t(TABLE_LABEL[id]), d, (v, k) => (typeof v === "number" && d.qs[k] ? U.value(v, d.qs[k]!) : v)) }];
    });
    await saveExport(`${baseOf(useStore.getState().fileName)} tables.xlsx`, workbook(sheets), { name: "Excel", extensions: ["xlsx"] });
  };
  const spectrumShown = !!active && CASE_TABLES.includes(active) && heads.some(({ c }) => c.spectrum);
  const activeEnvKind = active ? TABLE_ENVELOPE_KIND[active] : undefined;
  const notRunCases = active && CASE_TABLES.includes(active)
    ? heads.flatMap(({ c }) => {
        const reason = notRunStoppedReason(c);
        return reason ? [`${resultLabel(c, model, stageTables.get(c.id))}: ${t("cs.failed", { reason })}`] : [];
      })
    : [];
  const omittedCases = activeEnvKind
    ? heads.filter(({ c }) => c.envelopes !== undefined && !c.envelopes.includes(activeEnvKind)).map(({ c }) => resultLabel(c, model, stageTables.get(c.id)))
    : [];
  return (
    <Dialog
      title={t("tbl.title")}
      wide
      beforeClose={confirmLeaveEdit}
      buttons={
        <>
          <button onClick={() => void handleChoose()}>{t("tbl.choose")}</button>
          <button disabled={!tables.length || loading} onClick={() => void exportExcel()} data-testid="tbl-export-excel-btn">
            {t("tbl.exportExcel")}
          </button>
          <button
            disabled={isEditing}
            onClick={() => importInputRef.current?.click()}
            data-testid="tbl-import-excel-btn"
          >
            {t("tbl.importExcel")}
          </button>
          <input
            ref={importInputRef}
            type="file"
            accept=".xlsx"
            style={{ display: "none" }}
            data-testid="tbl-import-file"
            onChange={(e) => {
              const f = e.target.files?.[0];
              e.target.value = "";
              void handleImportFile(f);
            }}
          />
          <button onClick={() => void handleClose()}>{t("dlg.close")}</button>
        </>
      }
    >
      <div className="tabs">
        {tables.map((id) => (
          <button key={id} className={active === id ? "tab active" : "tab"} title={readOnlyReason(id) ?? undefined} onClick={() => void switchTab(id)}>
            {t(TABLE_LABEL[id])}
          </button>
        ))}
      </div>
      {!tables.length && <p className="hint note">{t("tbl.noneLeft")}</p>}
      {active === "reactions" && model.springs.length > 0 && <p className="hint note">{t("tbl.springReactions")}</p>}
      {active === "areaForces" && <p className="hint">{t("tbl.areaForcesHint")}</p>}
      {active === "baseReactions" && <p className="hint">{t("tbl.baseReactionsHint")}</p>}
      {(active === "storyDrifts" || active === "jointDrifts") && <p className="hint">{t("tbl.driftsHint")}</p>}
      {active === "storyForces" && <p className="hint">{t("tbl.storyForcesHint")}</p>}
      {(active === "diaphragmCm" || active === "modalDiaphragmCm") && <p className="hint">{t("tbl.diaphragmCmHint")}</p>}
      {active === "diaphragmAccelerations" && <p className="hint">{t("tbl.diaphragmAccelerationsHint")}</p>}
      {active === "lateralLoads" && <p className="hint">{t("tbl.lateralLoadsHint")}</p>}
      {(active === "pierForces" || active === "spandrelForces") && <p className="hint">{t("tbl.pierForcesHint")}</p>}
      {notRunCases.length > 0 && (
        <p className="error" data-testid="table-not-run-reason">
          {notRunCases.join("; ")}
        </p>
      )}
      {spectrumShown && <p className="hint">{t("tbl.spectrumHint")}</p>}
      {activeEnvKind && omittedCases.length > 0 && (
        <p className="hint note" data-testid="table-envelopes-omitted">
          {t("tbl.envelopesNotKept", { kind: t(`hc.env.${activeEnvKind}` as Key), cases: omittedCases.join(", ") })}
        </p>
      )}
      {(active === "frameModifiers" || active === "areaModifiers") && <p className="hint">{t("tbl.modifiersHint")}</p>}
      {loadError && <p className="error">{loadError}</p>}
      {(active === "generatedHinges" || active === "hingeAssignments") && hingeLibrary.loadError && (
        <p className="error" data-testid="table-hinge-library-error">
          {t("df.hlLoadError", { msg: hingeLibrary.loadError })}
        </p>
      )}
      {active === "acceptance" && accLoading && !accTables && <p className="hint note">{t("status.busy.acceptance")}</p>}
      {active === "acceptance" && !accLoading && !accTables && acceptanceError && (
        <p className="error">{acceptanceError.kind === "no_results" ? t("msg.caseGone") : acceptanceError.message}</p>
      )}
      {active && active !== "acceptance" && !data && !loadError && (
        <div className="table-progress">
          <progress max={Math.max(1, values.total)} value={values.done} />
          <span className="hint note">{t("tbl.loading", { done: values.done, all: values.total })}</span>
          <button onClick={() => stopRef.current()}>{t("tbl.stop")}</button>
        </div>
      )}
      {values.stopped && values.done < values.total && <p className="hint note">{t("tbl.stopped", { done: values.done, all: values.total })}</p>}
      {active === "acceptance" && accTables && (
        <>
          {accTables.nothingNote && (
            <p className="hint note" data-testid="table-acceptance-nothing">
              {accTables.nothingNote}
            </p>
          )}
          {accTables.carriedNote && (
            <p className="hint note" data-testid="table-acceptance-carried">
              {accTables.carriedNote}
            </p>
          )}
          {accTables.summaryChecks.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceSummary")}</h4>
              <Grid key="acceptance-summary" id={active} testId="table-acceptance-summary" data={accTables.summaryChecks} />
            </>
          )}
          <h4 className="subtable-title">{t("tbl.acceptanceChecks")}</h4>
          <Grid key="acceptance-checks" id={active} testId="table-acceptance-checks" data={accTables.checks} />
          {accTables.drifts.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceDrifts")}</h4>
              <Grid key="acceptance-drifts" id={active} testId="table-acceptance-drifts" data={accTables.drifts} />
            </>
          )}
          {accTables.driftProfiles.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceDriftProfiles")}</h4>
              <Grid key="acceptance-drift-profiles" id={active} testId="table-acceptance-drift-profiles" data={accTables.driftProfiles} />
            </>
          )}
          {accTables.forces.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceForces")}</h4>
              <Grid key="acceptance-forces" id={active} testId="table-acceptance-forces" data={accTables.forces} />
            </>
          )}
          <h4 className="subtable-title">{t("tbl.acceptanceComponents")}</h4>
          <Grid key="acceptance-components" id={active} testId="table-acceptance-components" data={accTables.components} />
          {accTables.bands.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceBands")}</h4>
              <Grid key="acceptance-bands" id={active} testId="table-acceptance-bands" data={accTables.bands} />
            </>
          )}
          {accTables.records.rows.length > 0 && (
            <>
              <h4 className="subtable-title">{t("tbl.acceptanceRecords")}</h4>
              <Grid key="acceptance-records" id={active} testId="table-acceptance-records" data={accTables.records} />
            </>
          )}
        </>
      )}
      {importState && (
        <ImportExcelPanel
          fileName={importState.fileName}
          sheets={importState.sheets}
          readError={importState.error}
          model={model}
          onClose={() => setImportState(null)}
        />
      )}
      {!importState && active && active !== "acceptance" && isEditing && activeDef && (
        <TableEditor
          key={`${active}-edit`}
          def={activeDef}
          model={model}
          onDirtyChange={setEditDirty}
          onExit={() => {
            setEditingTable(null);
            setEditDirty(false);
          }}
        />
      )}
      {!importState && active && active !== "acceptance" && !isEditing && data && (
        <Grid key={active} id={active} data={data} canEdit={!!activeDef} readOnlyReason={readOnlyReason(active)} onEdit={() => setEditingTable(active)} />
      )}
    </Dialog>
  );
}

/** One table: column headers sort it (ascending, descending, back to the table's order); the row under them filters each column. */
function Grid(props: { id: TableId; testId?: string; data: TableData; canEdit?: boolean; readOnlyReason?: string | null; onEdit?: () => void }) {
  const { head, qs, rows, warnRows } = props.data;
  const U = useUnits();
  const [sort, setSort] = useState<SortBy | null>(null);
  const [filters, setFilters] = useState<string[]>(() => head.map(() => ""));
  const shown = (v: Cell, k: number) => (typeof v === "number" ? num(qs[k] ? U.value(v, qs[k]) : v) : v);
  const order = useMemo(() => viewRows(rows, shown, filters, sort), [rows, filters, sort, U, qs]); // eslint-disable-line react-hooks/exhaustive-deps
  const wrap = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState({ top: 0, height: 600 });
  const virtual = order.length > ALL_ROWS;
  const first = virtual ? Math.max(0, Math.floor(scroll.top / ROW_HEIGHT) - 10) : 0;
  const last = virtual ? Math.min(order.length, first + Math.ceil(scroll.height / ROW_HEIGHT) + 30) : order.length;
  const clickHead = (k: number) => setSort((s) => (s?.col !== k ? { col: k, dir: 1 } : s.dir === 1 ? { col: k, dir: -1 } : null));
  const csvText = () => {
    const line = (r: Cell[]) => r.map((v, k) => `"${String(shown(v, k)).replace(/"/g, '""')}"`).join(",");
    return [line(head), ...order.map((i) => line(rows[i]))].join("\n");
  };
  /** The table as shown (filters and order) as a CSV file (UTF-8 with a byte-order mark, which Excel reads). */
  const saveCsv = () =>
    void saveExport(`${baseOf(useStore.getState().fileName)} ${t(TABLE_LABEL[props.id])}.csv`, new TextEncoder().encode("\ufeff" + csvText() + "\n"), {
      name: "CSV",
      extensions: ["csv"],
    });
  const copy = () => {
    const csv = csvText();
    void navigator.clipboard.writeText(csv).then(
      () => useStore.getState().notify(t("tbl.copied")),
      () => useStore.getState().notify(t("tbl.copyFailed"), "error"),
    );
  };
  return (
    <>
      <div className="row table-tools">
        <span className="hint note">{order.length === rows.length ? t("tbl.rows", { n: rows.length }) : t("tbl.rowsOf", { n: order.length, all: rows.length })}</span>
        {filters.some((f) => f.trim()) && <button onClick={() => setFilters(head.map(() => ""))}>{t("tbl.clearFilters")}</button>}
        {props.canEdit && props.onEdit ? (
          <button onClick={props.onEdit} data-testid="tbl-edit-btn">
            {t("tbl.edit")}
          </button>
        ) : props.readOnlyReason ? (
          <button disabled title={props.readOnlyReason} data-testid="tbl-edit-btn">
            {t("tbl.edit")}
          </button>
        ) : null}
        <button onClick={copy}>{t("tbl.copy")}</button>
        <button onClick={saveCsv}>{t("tbl.saveCsv")}</button>
      </div>
      <div
        className="table-wrap"
        ref={wrap}
        onScroll={(e) => virtual && setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
      >
        <table className="data" data-testid={props.testId ?? `table-${props.id}`}>
          <thead>
            <tr>
              {head.map((h, k) => (
                <th key={k} aria-sort={sort?.col === k ? (sort.dir === 1 ? "ascending" : "descending") : "none"}>
                  <button className="sort-head" title={t("tbl.sortTitle")} onClick={() => clickHead(k)}>
                    {h} {sort?.col === k ? (sort.dir === 1 ? "▲" : "▼") : ""}
                  </button>
                </th>
              ))}
            </tr>
            <tr className="filters">
              {head.map((h, k) => (
                <th key={k}>
                  <input
                    aria-label={t("tbl.filter", { col: h })}
                    placeholder={t("tbl.filterHint")}
                    value={filters[k] ?? ""}
                    onChange={(e) => {
                      const v = e.target.value;
                      setFilters((f) => f.map((x, j) => (j === k ? v : x)));
                      wrap.current?.scrollTo({ top: 0 });
                    }}
                  />
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {first > 0 && <tr className="spacer" aria-hidden style={{ height: first * ROW_HEIGHT }} />}
            {order.slice(first, last).map((i) => (
              <tr key={i} className={warnRows?.[i] ? "warn" : undefined} style={virtual ? { height: ROW_HEIGHT } : undefined}>
                {rows[i].map((v, k) => (
                  <td key={k} className={typeof v === "number" ? "num" : ""}>
                    {shown(v, k)}
                  </td>
                ))}
              </tr>
            ))}
            {last < order.length && <tr className="spacer" aria-hidden style={{ height: (order.length - last) * ROW_HEIGHT }} />}
          </tbody>
        </table>
      </div>
    </>
  );
}
