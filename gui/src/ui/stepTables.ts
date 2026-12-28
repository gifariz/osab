// The step tables and histories of cases with steps, fetched when a window first shows them and kept for the
// run: the step picker reads a step's level, the pushover curve the histories.

import { useEffect, useState } from "react";


import { backend } from "../ipc/backend";
import type { Histories, Results, StepRow, StepTable } from "../model/types";
import { useStore } from "../state/store";

const tables = new Map<string, Promise<StepTable | null>>();
const resolvedTables = new Map<string, StepTable | null>();
const histories = new Map<string, Promise<Histories | null>>();

/** Index of a result of case `id` (any of its results: they share the step table). */
const indexOf = (r: Results, id: string) => r.cases.findIndex((c) => c.id === id && !!c.steps);

/** Synchronous lookup of an already-fetched step table (or directly from `results.case_steps` if present). */
export function cachedStepTable(results: Results | null | undefined, id: string, run?: number): StepTable | null {
  if (!results) return null;
  const direct = results.case_steps?.find((x) => x.case === id);
  if (direct) return { coordinate: direct.coordinate, rows: direct.rows, ...(direct.stages?.length ? { stages: direct.stages } : {}) };
  const r = run ?? useStore.getState().resultsRun;
  return resolvedTables.get(`${r}|${id}`) ?? null;
}

/** The step table of case `id` of these results of run `run`, fetched once (null: none). */
export function stepTableFor(results: Results, id: string, run: number): Promise<StepTable | null> {
  const i = indexOf(results, id);
  if (i < 0) return Promise.resolve(null);
  const key = `${run}|${id}`;
  if (!tables.has(key)) {
    tables.set(
      key,
      backend
        .stepTable(i)
        .catch(() => null)
        .then((tbl) => {
          resolvedTables.set(key, tbl);
          return tbl;
        }),
    );
  }
  return tables.get(key)!;
}

/** The step table of case `id` of these results (null: none, or not fetched yet). */
export function useStepTable(results: Results | null, id: string | null): StepTable | null {
  const run = useStore((s) => s.resultsRun);
  const [table, setTable] = useState<StepTable | null>(() => (results && id !== null ? cachedStepTable(results, id, run) : null));
  useEffect(() => {
    if (!results || id === null) {
      setTable(null);
      return;
    }
    const cached = cachedStepTable(results, id, run);
    if (cached) {
      setTable(cached);
      return;
    }
    setTable(null);
    const i = indexOf(results, id);
    if (i < 0) return;
    let live = true;
    void stepTableFor(results, id, run).then((t) => live && setTable(t));
    return () => {
      live = false;
    };
  }, [results, id, run]);
  return table;
}

/** The step tables of the cases of `ids` (in that order; a case without one, or not fetched yet: null). */
export function useStepTables(results: Results | null, ids: string[]): (StepTable | null)[] {
  const run = useStore((s) => s.resultsRun);
  const [out, setOut] = useState<(StepTable | null)[]>([]);
  const key = ids.join("\u0001");
  useEffect(() => {
    setOut([]);
    if (!results) return;
    let live = true;
    void Promise.all(ids.map((id) => stepTableFor(results, id, run))).then((t) => live && setOut(t));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [results, key, run]);
  return out;
}

/** The histories of monitors `monitors` of each case of `ids` (in that order; a case without them: null). */
export function useHistories(results: Results | null, ids: string[], monitors: string[]): (Histories | null)[] {
  const run = useStore((s) => s.resultsRun);
  const [out, setOut] = useState<(Histories | null)[]>([]);
  const key = `${ids.join("\u0001")}\u0002${monitors.join("\u0001")}`;
  useEffect(() => {
    setOut([]);
    if (!results || !monitors.length) return;
    let live = true;
    void Promise.all(
      ids.map((id) => {
        const i = indexOf(results, id);
        if (i < 0) return Promise.resolve(null);
        const k = `${run}|${id}|${monitors.join("\u0001")}`;
        if (!histories.has(k)) histories.set(k, backend.histories(i, monitors).catch(() => null));
        return histories.get(k)!;
      }),
    ).then((h) => live && setOut(h));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [results, key, run]);
  return out;
}

/** A saved step's place along its case as the picker says it: its load level, its time, or its stage. */
export function stepCoordinate(table: StepTable, number: number): { key: "side.stepLevel" | "side.stepTime" | "side.stepStage"; value: string } | null {
  const row = table.rows.find((r) => r.number === number);
  if (!row) return null;
  if (table.coordinate === "time") return { key: "side.stepTime", value: String(Number(row.time.toPrecision(6))) };
  if (table.coordinate === "stage") return { key: "side.stepStage", value: table.stages?.[row.stage - 1] ?? String(row.stage) };
  return { key: "side.stepLevel", value: String(Number(row.level.toPrecision(4))) };
}

/** Whether a saved row keeps its values (a snapshot: the views and tables can show it). */
export const isSnapshot = (r: StepRow) => (r.flags & 1) !== 0;

/**
 * A history plot's cursor over the rows of case `id`'s step table: it moves over every
 * row (the readout is the row's), and the views follow only to a row that keeps its values. `shown` is the row the
 * views show when it is a step of this case; `away` is set when the cursor is on a row without values.
 */
export function useStepCursor(table: StepTable | null, id: string | null) {
  const caseKey = useStore((s) => s.display.caseId);
  const setDisplay = useStore((s) => s.setDisplay);
  const [shownCase, shownStep] = caseKey?.split("|") ?? [];
  const shown = table && id !== null && shownCase === id && shownStep !== undefined ? table.rows.findIndex((r) => String(r.number) === shownStep) : -1;
  const [row, setRow] = useState<number | null>(null);
  // A step picked elsewhere (the results picker) moves the cursor there.
  useEffect(() => setRow(null), [caseKey, table]);
  const cursor = row ?? (shown >= 0 ? shown : null);
  const onCursor = (i: number) => {
    const r = table?.rows[i];
    if (!r || id === null) return;
    setRow(i);
    if (isSnapshot(r)) setDisplay({ caseId: `${id}|${r.number}` });
  };
  const away = cursor !== null && table && !isSnapshot(table.rows[cursor]) ? { step: table.rows[cursor].number, shown: shown >= 0 ? table.rows[shown].number : null } : null;
  return { cursor, onCursor, away };
}
