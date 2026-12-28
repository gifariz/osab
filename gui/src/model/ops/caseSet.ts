// Edits of the case set: modal cases and mass sources. Each ends with the
// single-form rule (`putModalCases`, `putMassSources`), so a model that uses none of the case set's fields
// stays as before.

import { firstModal, massSourceIds, massSources, modalCases, modalIds, modalOf, putMassSources, putModalCases } from "../caseSet";
import type { Id, MassSource, ModalCase, Model } from "../types";
import { caseAndComboIds, isLargeCase, multiStepPattern, patternNeedsModes, renameNotRun } from "./cases";
import { EditError, checkNewId, clone } from "./shared";
import { cleanMassSource } from "./supports";

/** The name the default mass source shows when the model gives it none. */
export const DEFAULT_SOURCE = "Default";

/** The mass sources with a name each (the default one without a name shown as `DEFAULT_SOURCE`); never empty. */
export function namedMassSources(m: Model): (MassSource & { id: Id })[] {
  const list = massSources(m);
  if (!list.length) return [{ id: DEFAULT_SOURCE }];
  return list.map((s) => ({ ...s, id: s.id ?? DEFAULT_SOURCE }));
}

/** The checks of a modal case's own fields: modes, Ritz starts, mass source, starting stiffness. */
function checkModal(m: Model, mc: ModalCase, isFirst: boolean) {
  if (!(Number.isInteger(mc.modes) && mc.modes >= 1)) throw new EditError("err.modes");
  if (mc.type === "ritz") {
    if (!mc.starts?.length) throw new EditError("err.ritzStarts");
    for (const s of mc.starts) {
      if (s.pattern !== undefined && !m.load_patterns.some((p) => p.id === s.pattern)) throw new EditError("err.massPattern", { id: s.pattern });
      if (s.cycles !== undefined && !(Number.isInteger(s.cycles) && s.cycles >= 0)) throw new EditError("err.ritzCycles");
    }
  }
  if (mc.mass_source !== undefined && !massSourceIds(m).includes(mc.mass_source)) throw new EditError("err.unknownMassSource", { id: mc.mass_source });
  if (mc.stiffness_from !== undefined && mc.stiffness !== undefined) throw new EditError("err.modalStiffness", { id: mc.id });
  if (mc.stiffness_from !== undefined) {
    const target = m.load_cases.find((c) => c.id === mc.stiffness_from);
    if (!target || (!target.nonlinear && !target.cracked)) {
      throw new EditError("err.modalStiffnessFrom", { id: mc.id, named: mc.stiffness_from });
    }
    if (isLargeCase(target)) {
      throw new EditError("err.modalStiffnessLarge", { id: mc.id, named: mc.stiffness_from });
    }
    if (target.cracked) {
      const mp = multiStepPattern(m, target);
      if (mp !== undefined) throw new EditError("err.crackedMultiStepTarget", { id: mc.id, named: mc.stiffness_from, pattern: mp });
      if (isFirst && m.load_patterns.some(patternNeedsModes)) {
        throw new EditError("err.modalFirstCrackedAutoModes", { id: mc.id, cr: mc.stiffness_from });
      }
      const histUsers = (m.history_cases ?? [])
        .filter(
          (h) =>
            (h.type !== "direct" ||
              h.modal !== undefined ||
              h.damping?.modal !== undefined ||
              h.damping?.rayleigh?.period_ratios !== undefined) &&
            modalOf(m, h)?.id === mc.id,
        )
        .map((h) => h.id);
      if (histUsers.length) {
        throw new EditError("err.modalUsedByHistoryCracked", { id: mc.id, list: histUsers.join(", "), cr: mc.stiffness_from });
      }
    } else if (target.nonlinear) {
      if (isFirst && m.load_patterns.some(patternNeedsModes)) {
        throw new EditError("err.modalFirstNlAutoModes", { id: mc.id, named: mc.stiffness_from });
      }
      const specUsers = (m.spectrum_cases ?? [])
        .filter((s) => modalOf(m, s)?.id === mc.id)
        .map((s) => s.id);
      if (specUsers.length) {
        throw new EditError("err.modalUsedBySpectrumNl", { id: mc.id, list: specUsers.join(", "), named: mc.stiffness_from });
      }
      const modalHistUsers = (m.history_cases ?? [])
        .filter((h) => h.type !== "direct" && modalOf(m, h)?.id === mc.id)
        .map((h) => h.id);
      if (modalHistUsers.length) {
        throw new EditError("err.modalUsedByHistoryNl", { id: mc.id, list: modalHistUsers.join(", "), named: mc.stiffness_from });
      }
    }
  }
}

/** A modal case as kept: Ritz starts only for Ritz, the case set's fields only when given. */
function cleanModal(mc: ModalCase, id: Id): ModalCase {
  const out: ModalCase = { id, modes: mc.modes };
  if (mc.type === "ritz") {
    out.type = "ritz";
    out.starts = mc.starts!.map((s) => ({ ...(s.accel ? { accel: s.accel } : { pattern: s.pattern }), ...(s.cycles ? { cycles: s.cycles } : {}) }));
  }
  if (mc.mass_source !== undefined) out.mass_source = mc.mass_source;
  if (mc.stiffness_from !== undefined) out.stiffness_from = mc.stiffness_from;
  if (mc.stiffness === "unstressed") out.stiffness = "unstressed";
  return out;
}

/**
 * Adds (`oldId` null, at the end) or edits a modal case. Its name is unique among cases and combinations; renaming
 * follows into the spectrum cases that name it and the cases not to run.
 */
export function setModalCase(m: Model, oldId: Id | null, mc: ModalCase): Model {
  const id = mc.id.trim();
  checkNewId([...caseAndComboIds(m), ...modalIds(m)], oldId, id, "modal");
  if (oldId !== null && !modalIds(m).includes(oldId)) throw new EditError("err.unknownModal", { id: oldId });
  const clean = cleanModal(mc, id);
  const existing = modalCases(m);
  const isFirst = oldId === null ? existing.length === 0 : existing[0]?.id === oldId;
  checkModal(m, clean, isFirst);
  const model = clone(m);
  const list = modalCases(model).map((x) => x);
  const i = oldId === null ? -1 : list.findIndex((x) => x.id === oldId);
  if (i >= 0) list[i] = clean;
  else list.push(clean);
  if (oldId !== null && oldId !== id) {
    for (const c of model.spectrum_cases ?? []) if (c.modal === oldId) c.modal = id;
    for (const c of model.history_cases ?? []) if (c.modal === oldId) c.modal = id;
    renameNotRun(model, oldId, id);
  }
  return putModalCases(model, list);
}

/** Deletes a modal case; refused while a spectrum case uses it (by name, or as the first one). */
export function deleteModalCase(m: Model, id: Id): Model {
  if (!modalIds(m).includes(id)) throw new EditError("err.unknownModal", { id });
  const users = [...(m.spectrum_cases ?? []), ...(m.history_cases ?? [])].filter((c) => modalOf(m, c)?.id === id).map((c) => c.id);
  if (users.length) throw new EditError("err.modalInUse", { id, list: users.join(", ") });
  const model = clone(m);
  renameNotRun(model, id, null);
  return putModalCases(model, modalCases(model).filter((x) => x.id !== id));
}

/** The checks of a mass source's loads. */
function checkSourceLoads(m: Model, src: MassSource) {
  for (const l of src.loads ?? []) {
    if (!m.load_patterns.some((c) => c.id === l.pattern)) throw new EditError("err.massPattern", { id: l.pattern });
    if (!Number.isFinite(l.scale)) throw new EditError("err.massScale");
  }
}

/**
 * Define > Mass Sources: adds (`oldId` null, at the end) or edits a named mass source (the first is the default).
 * Renaming follows into the modal cases that name it.
 */
export function setNamedMassSource(m: Model, oldId: Id | null, src: MassSource & { id: Id }): Model {
  const id = src.id.trim();
  const model = clone(m);
  const list = namedMassSources(model);
  const names = list.map((s) => s.id);
  checkNewId(names, oldId, id, "massSource");
  if (oldId !== null && !names.includes(oldId)) throw new EditError("err.unknownMassSource", { id: oldId });
  checkSourceLoads(m, src);
  const clean: MassSource = { id, ...cleanMassSource(src) };
  const i = oldId === null ? -1 : names.indexOf(oldId);
  if (i >= 0) list[i] = clean as MassSource & { id: Id };
  else list.push(clean as MassSource & { id: Id });
  if (oldId !== null && oldId !== id) {
    for (const mc of modalCases(model)) if (mc.mass_source === oldId) mc.mass_source = id;
    for (const hc of model.history_cases ?? []) if (hc.mass_source === oldId) hc.mass_source = id;
  }
  return putMassSources(model, list);
}

/**
 * Deletes a mass source; refused while a modal case uses it (by name, or as the default one when another source
 * would take its place). Deleting the last one leaves the default settings.
 */
export function deleteMassSource(m: Model, id: Id): Model {
  const list = namedMassSources(m);
  if (!list.some((s) => s.id === id)) throw new EditError("err.unknownMassSource", { id });
  const isFirst = list[0].id === id;
  const users = [
    ...modalCases(m)
      .filter((mc) => mc.mass_source === id || (mc.mass_source === undefined && isFirst && list.length > 1))
      .map((mc) => mc.id),
    ...(m.history_cases ?? [])
      .filter((hc) => hc.mass_source === id)
      .map((hc) => hc.id),
  ];
  if (users.length) throw new EditError("err.massSourceInUse", { id, list: users.join(", ") });
  return putMassSources(clone(m), list.filter((s) => s.id !== id));
}

/**
 * The default (first) mass source and the first modal case (null = none) in one edit (`massSource.setDefault`).
 * The case set's fields of both are kept; the other sources and modal cases stay as they are.
 */
export function setMassSource(m: Model, source: MassSource, modal: ModalCase | null): Model {
  checkSourceLoads(m, source);
  const first = firstModal(m);
  const kept = first ? { mass_source: first.mass_source, stiffness_from: first.stiffness_from, stiffness: first.stiffness } : {};
  const next = modal ? cleanModal({ ...modal, ...kept }, modal.id.trim() || "Modal") : null;
  if (next) checkModal(m, next, true);
  if (next && caseAndComboIds(m).includes(next.id)) throw new EditError("err.modalName", { id: next.id });
  if (next) checkNewId(modalIds(m).slice(1), null, next.id, "modal");
  if (!next && first) {
    const users = (m.spectrum_cases ?? []).filter((c) => modalOf(m, c)?.id === first.id).map((c) => c.id);
    if (users.length) throw new EditError("err.modalForSpectrum", { list: users.join(", ") });
  }
  const model = clone(m);
  // The default source, in its place (a named one keeps its name).
  const cleaned = cleanMassSource(source);
  if (model.mass_sources?.length) model.mass_sources[0] = { ...(model.mass_sources[0].id !== undefined ? { id: model.mass_sources[0].id } : {}), ...cleaned };
  else if (cleaned) model.mass_source = cleaned;
  else delete model.mass_source;
  const list = modalCases(model).map((x) => x);
  if (next) {
    if (list.length) list[0] = next;
    else list.push(next);
  } else list.shift();
  if (first && first.id !== next?.id) {
    renameNotRun(model, first.id, next?.id ?? null);
    for (const c of model.spectrum_cases ?? []) if (c.modal === first.id && next) c.modal = next.id;
  }
  return putModalCases(model, list);
}
