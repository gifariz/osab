import { t } from "../../i18n";
import { editErrorText } from "../../i18n/editError";
import { consumeConversion } from "../../model/fileUnits";
import { withLabels } from "../../model/labels";
import { EditError, newModel } from "../../model/ops";
import { withUnits } from "../../model/ops/settings";
import { consumeStrippedHistory } from "../../model/timeHistory";
import type { Id, Model } from "../../model/types";
import { viewOptionsOf } from "../../scene/viewOptions";
import { unitSystemOf } from "../../units/units";
import { acceptanceFingerprint } from "./results";
import { emptySelection, filterSelection, type SelectionKey } from "./selection";
import { defaultDrawProps } from "./tools";
import { defaultView } from "./views";
import { readViewState } from "../viewState";
import type { SliceCreator, Store } from "../store";

export interface EditOptions {
  /** Replace the model without recording an undo entry or resetting transient UI state. */
  undo: false;
  /** Leave the dirty flag as it is when completing an existing edit. */
  markDirty?: boolean;
}

type DocumentUpdate = Partial<Omit<Store, "model">>;
type DocumentReplacement = { replace: DocumentUpdate };

export interface DocumentSlice {
  model: Model;
  filePath: string | null;
  fileName: string;
  dirty: boolean;
  past: Model[];
  future: Model[];
  /** Goes up each time a model is loaded or created (the view then fits it). */
  loadId: number;
  /** `keepResults`: the results stay (the caller deletes those the change makes wrong). */
  edit(fn: (m: Model) => Model, keepSelection?: boolean, keepResults?: boolean, options?: EditOptions): boolean;
  undo(): void;
  redo(): void;
  load(model: Model, fileName: string, filePath: string | null): void;
  /** The model is saved; `whole` false: something of it is not (its results), so closing it still asks. */
  markSaved(fileName: string, filePath: string | null, whole?: boolean): void;
}

export const UNDO_LIMIT = 200;

export function startModel(): Model {
  return newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
}

export const createDocumentSlice = (model: Model): SliceCreator<DocumentSlice> => (set, get) => {
  const document = {
    model,
    filePath: null,
    fileName: "Untitled.osab",
    dirty: false,
    past: [],
    future: [],
    loadId: 0,

    edit(fn, keepSelection = true, keepResults = false, options?: EditOptions | DocumentReplacement) {
      const s = get();
      let next: Model;
      try {
        next = fn(s.model);
      } catch (e) {
        if (e instanceof EditError) {
          set({ notice: { text: editErrorText(e), level: "error" } });
          return false;
        }
        throw e;
      }
      const apply = (patch: DocumentUpdate) => set({ model: next, ...patch });
      if (options && "replace" in options) {
        apply(options.replace);
        return true;
      }
      if (next === s.model) return true;
      const accStale = !keepResults || (s.acceptanceSig !== null && acceptanceFingerprint(next) !== s.acceptanceSig);
      if (options?.undo === false) {
        const hadResults = s.results !== null && !keepResults;
        apply({
          ...(options.markDirty === false ? {} : { dirty: true }),
          ...(keepResults ? {} : { results: null, meshView: null }),
          ...(accStale ? { acceptance: null, acceptanceSig: null } : {}),
          ...(hadResults ? {
            display: { ...s.display, mode: "model" },
            notice: { text: t("msg.resultsCleared"), level: "info" },
          } : {}),
        });
        return true;
      }
      next = withLabels(next);
      const nodes = new Set(next.nodes.map((n) => n.id));
      const ids: Record<SelectionKey, Set<Id>> = {
        nodes,
        frames: new Set(next.frames.map((e) => e.id)),
        links: new Set(next.links.map((l) => l.id)),
        areas: new Set(next.areas.map((a) => a.id)),
      };
      const patterns = new Set(next.load_patterns.map((c) => c.id));
      const display = { ...s.display };
      if (display.loadsPattern !== null && !patterns.has(display.loadsPattern)) display.loadsPattern = null;
      const hadResults = s.results !== null && !keepResults;
      if (hadResults) display.mode = "model";
      apply({
        dirty: true,
        past: [...s.past, s.model].slice(-UNDO_LIMIT),
        future: [],
        selection: keepSelection ? filterSelection(s.selection, (k, id) => ids[k].has(id)) : emptySelection,
        hidden: filterSelection(s.hidden, (k, id) => ids[k].has(id)),
        chainStart: s.chainStart && nodes.has(s.chainStart) ? s.chainStart : null,
        drawProps: defaultDrawProps(next, s.drawProps),
        results: keepResults ? s.results : null,
        meshView: keepResults ? s.meshView : null,
        ...(accStale ? { acceptance: null, acceptanceSig: null } : {}),
        memberPanel: null,
        highlight: emptySelection,
        display,
        notice: hadResults ? { text: t("msg.resultsCleared"), level: "info" } : s.notice,
      });
      return true;
    },

    undo() {
      const s = get();
      const prev = s.past.at(-1);
      if (!prev) return;
      const model = withUnits(prev, unitSystemOf(s.model.gui?.units));
      replaceModel(model, {
        past: s.past.slice(0, -1),
        future: [s.model, ...s.future],
        dirty: true,
        results: null,
        meshView: null,
        chainStart: null,
        areaCorners: [],
        measureStart: null,
        memberPanel: null,
        drawProps: defaultDrawProps(prev, s.drawProps),
        display: { ...s.display, mode: "model" },
        selection: emptySelection,
      });
    },

    redo() {
      const s = get();
      const next = s.future[0];
      if (!next) return;
      const model = withUnits(next, unitSystemOf(s.model.gui?.units));
      replaceModel(model, {
        past: [...s.past, s.model],
        future: s.future.slice(1),
        dirty: true,
        results: null,
        meshView: null,
        chainStart: null,
        areaCorners: [],
        measureStart: null,
        memberPanel: null,
        drawProps: defaultDrawProps(next, s.drawProps),
        display: { ...s.display, mode: "model" },
        selection: emptySelection,
      });
    },

    load(opened, fileName, filePath) {
      const model = withLabels(opened);
      // A file read in other units: say so (it is saved in kN and m).
      const from = consumeConversion();
      // Obsolete direct-history settings stripped on read: mark dirty and show a sticky notice.
      const stripped = consumeStrippedHistory();
      // The views, hidden and selected objects and display settings the file keeps (a results view shows once its results are in).
      const { display: savedDisplay, ...saved } = readViewState(model);
      replaceModel(model, {
        fileName,
        filePath,
        dirty: !!stripped,
        past: [],
        future: [],
        selection: emptySelection,
        chainStart: null,
        areaCorners: [],
        measureStart: null,
        tool: "select",
        view: defaultView(model),
        views: [defaultView(model)],
        activeView: 0,
        results: null,
        meshView: null,
        messages: [],
        memberPanel: null,
        highlight: emptySelection,
        drawProps: defaultDrawProps(model),
        display: { ...get().display, caseId: null, loadsPattern: null, ...savedDisplay, mode: "model", options: viewOptionsOf(model.gui?.viewOptions) },
        loadId: get().loadId + 1,
        hidden: emptySelection,
        prevHidden: emptySelection,
        ...saved,
      });
      const notes: string[] = [];
      if (from) notes.push(t("msg.fileConverted", { from }));
      if (stripped) {
        const list = stripped.cases.length <= 5
          ? stripped.cases.join(", ")
          : `${stripped.cases.slice(0, 5).join(", ")} (${stripped.cases.length})`;
        const key = stripped.constant && stripped.lineSearchOff
          ? "msg.historyStrippedBoth"
          : stripped.constant
            ? "msg.historyStrippedConstant"
            : "msg.historyStrippedLineSearch";
        notes.push(t(key, { list }));
      }
      set({
        notice: notes.length
          ? { text: notes.join(" "), level: "info", ...(stripped ? { sticky: true } : {}) }
          : null,
      });
    },

    markSaved(fileName, filePath, whole = true) {
      set({ fileName, filePath, dirty: !whole });
    },
  } satisfies DocumentSlice;

  function replaceModel(model: Model, replace: DocumentUpdate) {
    document.edit(() => model, undefined, undefined, { replace });
  }

  return document;
};
