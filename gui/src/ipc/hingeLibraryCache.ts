// Per-model cache for backend `generatedHinges` so Define > Hinges, Object Properties, and Tables
// call the model crate at most once per model change (never per row, staying fast on 920+ walls).

import { useEffect, useState } from "react";

import { EMPTY_HINGE_LIBRARY, hasLegacyWalls, type GeneratedHingesReply } from "../model/hingeLibrary";
import type { Model } from "../model/types";
import { backend } from "./backend";

const resolvedCache = new WeakMap<Model, GeneratedHingesReply>();
const inflightCache = new WeakMap<Model, Promise<GeneratedHingesReply>>();

function needsBackendHingeLibrary(model: Model): boolean {
  if (hasLegacyWalls(model)) return true;
  if (model.hinge_rules && model.hinge_rules.length > 0) return true;
  const hasWallDef = (model.hinge_properties ?? []).some((p) => p.type === "fiber-wall" && p.behaviour !== "capacity");
  if (!hasWallDef) return false;
  return (
    model.areas.some((a) => !!a.hinges?.length) ||
    model.area_sections.some((s) => !!s.hinges?.length)
  );
}

/** Fetches (or returns cached) generated hinges and solver refusals for `model`. */
export function fetchGeneratedHinges(model: Model): Promise<GeneratedHingesReply> {
  if (!needsBackendHingeLibrary(model)) {
    return Promise.resolve(EMPTY_HINGE_LIBRARY);
  }
  const done = resolvedCache.get(model);
  if (done) return Promise.resolve(done);
  const pending = inflightCache.get(model);
  if (pending) return pending;
  const p = backend
    .generatedHinges(model)
    .then((reply) => {
      resolvedCache.set(model, reply);
      inflightCache.delete(model);
      return reply;
    })
    .catch((err: unknown) => {
      inflightCache.delete(model);
      const msg = err instanceof Error ? err.message : String(err ?? "unknown error");
      return { ...EMPTY_HINGE_LIBRARY, loadError: msg || "unknown error" };
    });
  inflightCache.set(model, p);
  return p;
}

/** Synchronous cache lookup (returns `EMPTY_HINGE_LIBRARY` when nothing is needed or not yet loaded). */
export function peekGeneratedHinges(model: Model): GeneratedHingesReply | undefined {
  if (!needsBackendHingeLibrary(model)) return EMPTY_HINGE_LIBRARY;
  return resolvedCache.get(model);
}

/** React hook: resolves `generatedHinges(model)` once per `model` reference and caches it. */
export function useGeneratedHinges(model: Model): GeneratedHingesReply {
  const [reply, setReply] = useState<GeneratedHingesReply>(() => peekGeneratedHinges(model) ?? EMPTY_HINGE_LIBRARY);

  useEffect(() => {
    const cached = peekGeneratedHinges(model);
    if (cached) {
      setReply(cached);
      return;
    }
    let cancelled = false;
    void fetchGeneratedHinges(model).then((r) => {
      if (!cancelled) setReply(r);
    });
    return () => {
      cancelled = true;
    };
  }, [model]);

  return peekGeneratedHinges(model) ?? reply;
}
