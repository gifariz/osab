// The case set: several modal cases and named mass sources. A model keeps the
// single forms `modal` and `mass_source` when they say all (a file without the case set's fields stays as
// before), or the lists `modal_cases` and `mass_sources`, the first of each the default. Every reader goes
// through these accessors, the app's side of the solver's `Model::modal_cases`, `mass_sources` and `modal_of`.

import { usesTime } from "./timeHistory";
import type { Id, MassSource, ModalCase, ModalResults, Model, Results, SpectrumCase } from "./types";

/** The modal cases, the first the default one: `modal_cases`, or the single `modal`. */
export function modalCases(m: Pick<Model, "modal" | "modal_cases">): ModalCase[] {
  return m.modal_cases?.length ? m.modal_cases : m.modal ? [m.modal] : [];
}

/** The first (default) modal case, if any. */
export const firstModal = (m: Pick<Model, "modal" | "modal_cases">): ModalCase | undefined => modalCases(m)[0];

/** The names of the modal cases. */
export const modalIds = (m: Pick<Model, "modal" | "modal_cases">): Id[] => modalCases(m).map((c) => c.id);

/** Whether `id` names a modal case. */
export const isModal = (m: Pick<Model, "modal" | "modal_cases">, id: Id): boolean => modalCases(m).some((c) => c.id === id);

/** The modal case a spectrum case uses: the one it names, else the first. */
export function modalOf(m: Pick<Model, "modal" | "modal_cases">, c: Pick<SpectrumCase, "modal">): ModalCase | undefined {
  return c.modal === undefined ? firstModal(m) : modalCases(m).find((x) => x.id === c.modal);
}

/** Every modal case's results: the first (`modal`), then the others (`other_modal`), in the model's order. */
export function modalResultsOf(r: Pick<Results, "modal" | "other_modal"> | null | undefined): ModalResults[] {
  return r ? [...(r.modal ? [r.modal] : []), ...(r.other_modal ?? [])] : [];
}

/** The results of modal case `id` (null: the first). */
export function modalResultsFor(r: Pick<Results, "modal" | "other_modal"> | null | undefined, id: Id | null): ModalResults | undefined {
  const all = modalResultsOf(r);
  return id === null ? all[0] : (all.find((x) => x.id === id) ?? all[0]);
}

/** The mass sources as given, the first the default: `mass_sources`, or the single `mass_source`. */
export function massSources(m: Pick<Model, "mass_source" | "mass_sources">): MassSource[] {
  return m.mass_sources?.length ? m.mass_sources : m.mass_source ? [m.mass_source] : [];
}

/** The default mass source: the first given, else the defaults. */
export const defaultMassSource = (m: Pick<Model, "mass_source" | "mass_sources">): MassSource => massSources(m)[0] ?? {};

/** The names of the named mass sources (the list form). */
export const massSourceIds = (m: Pick<Model, "mass_source" | "mass_sources">): Id[] => (m.mass_sources ?? []).flatMap((s) => (s.id ? [s.id] : []));

/** Index of an optional mass source id in `massSources(m)`: undefined -> 0 (default), else matching id's index (or -1). */
export function massSourceIndex(m: Pick<Model, "mass_source" | "mass_sources">, id: Id | undefined): number {
  if (id === undefined) return 0;
  return massSources(m).findIndex((s) => s.id === id);
}

/** Whether two optional mass source ids resolve to the same mass source (matches the solver's `same_mass_source`). */
export function sameMassSource(m: Pick<Model, "mass_source" | "mass_sources">, a: Id | undefined, b: Id | undefined): boolean {
  const ia = massSourceIndex(m, a);
  const ib = massSourceIndex(m, b);
  return ia >= 0 && ib >= 0 && ia === ib;
}

/** Whether the modal case uses a field of the case set (file format 3): a mass source or a stiffness of its own. */
export const usesCaseSet = (mc: ModalCase): boolean => mc.mass_source !== undefined || mc.stiffness_from !== undefined || mc.stiffness !== undefined;

/** Whether the model uses a field of file format 3 (the solver's `Model::format_3_field`). */
export function usesFormat3(m: Pick<Model, "mass_sources" | "modal_cases" | "modal" | "spectrum_cases" | "load_cases"> & Partial<Pick<Model, "monitors" | "link_properties" | "time_functions" | "ground_motions" | "record_sets" | "history_cases" | "buckling_cases" | "load_combinations">>): boolean {
  return (
    usesTime(m) ||
    !!m.monitors?.length ||
    (m.link_properties ?? []).some((p) => Object.values(p.nonlinear ?? {}).some((law) => law?.law === "multilinear")) ||
    (m.load_cases ?? []).some((c) => c.nonlinear?.control !== undefined || c.nonlinear?.save !== undefined) ||
    !!m.mass_sources?.length ||
    !!m.modal_cases?.length ||
    (!!m.modal && usesCaseSet(m.modal)) ||
    (m.spectrum_cases ?? []).some((c) => c.modal !== undefined) ||
    (m.load_cases ?? []).some((c) => c.stiffness !== undefined)
  );
}

/**
 * Writes the single forms back where the lists say only what they would say (the solver's
 * `Model::tidy_case_set`): one mass source no modal case names becomes `mass_source` (without its name), one
 * modal case without a field of its own becomes `modal`. Changes `m` (a model the caller owns).
 */
export function tidyCaseSet(m: Model): Model {
  if (m.mass_sources?.length === 0) delete m.mass_sources;
  if (m.modal_cases?.length === 0) delete m.modal_cases;
  const sources = m.mass_sources;
  if (sources?.length === 1 && !m.mass_source) {
    const id = sources[0].id;
    const usedByCase = id !== undefined && (modalCases(m).some((mc) => mc.mass_source === id) || (m.history_cases ?? []).some((hc) => hc.mass_source === id));
    if (!usedByCase) {
      const { id: _, ...single } = sources[0];
      delete m.mass_sources;
      if (Object.keys(single).length) m.mass_source = single;
    }
  }
  const cases = m.modal_cases;
  if (cases?.length === 1 && !m.modal && !usesCaseSet(cases[0])) {
    m.modal = cases[0];
    delete m.modal_cases;
  }
  return m;
}

/**
 * Sets the modal cases, the first the default, then the single-form rule. A model in the single form that stays in
 * it keeps `modal` in its place (its file's field order). Changes `m`.
 */
export function putModalCases(m: Model, list: ModalCase[]): Model {
  if (!list.length) {
    delete m.modal;
    delete m.modal_cases;
  } else if (list.length === 1 && !m.modal_cases?.length && !usesCaseSet(list[0])) {
    m.modal = list[0];
  } else {
    delete m.modal;
    m.modal_cases = list;
  }
  return tidyCaseSet(m);
}

/**
 * Sets the mass sources, the first the default, then the single-form rule. A model in the single form that stays
 * in it keeps `mass_source` in its place. Changes `m`.
 */
export function putMassSources(m: Model, list: MassSource[]): Model {
  const named = (id: Id | undefined) =>
    id !== undefined && (modalCases(m).some((mc) => mc.mass_source === id) || (m.history_cases ?? []).some((hc) => hc.mass_source === id));
  if (!list.length) {
    delete m.mass_source;
    delete m.mass_sources;
  } else if (list.length === 1 && !m.mass_sources?.length && !named(list[0].id)) {
    const { id: _, ...single } = list[0];
    if (Object.keys(single).length) m.mass_source = single;
    else delete m.mass_source;
  } else {
    delete m.mass_source;
    m.mass_sources = list;
  }
  return tidyCaseSet(m);
}
