// What the app is working on now (opening, saving, meshing, loading results), for the status bar. A run has its
// own flag in the store (`running`).

import { create } from "zustand";

import type { Key } from "../i18n";

export type BusyKind = "opening" | "saving" | "meshing" | "loadingResults";

export interface BusyTask {
  kind: BusyKind;
  /** What exactly (e.g. "Loading shell forces of DEAD…"); missing: the kind's own text. */
  text?: string;
}

export const useBusy = create<{ tasks: BusyTask[] }>()(() => ({ tasks: [] }));

/** Runs `work`, shown in the status bar (as `text`, or the kind's text) until it ends. */
export async function busy<T>(kind: BusyKind, work: () => Promise<T>, text?: string): Promise<T> {
  const task: BusyTask = { kind, ...(text ? { text } : {}) };
  useBusy.setState((s) => ({ tasks: [...s.tasks, task] }));
  try {
    return await work();
  } finally {
    useBusy.setState((s) => ({ tasks: s.tasks.filter((x) => x !== task) }));
  }
}

/** The language-file key of a task's status text. */
export const busyKey = (kind: BusyKind): Key => `status.busy.${kind}` as Key;
