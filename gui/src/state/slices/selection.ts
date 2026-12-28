import type { Id } from "../../model/types";
import { filteredOut } from "../../scene/mesh";
import type { PickRef } from "../../scene/types";
import type { SliceCreator } from "../store";

/** Joints, members, links and areas (by id). */
export interface Selection {
  nodes: Id[];
  frames: Id[];
  links: Id[];
  areas: Id[];
}

export const SELECTION_KEYS = ["nodes", "frames", "links", "areas"] as const;
export type SelectionKey = (typeof SELECTION_KEYS)[number];
/** Selection list of each pick kind. */
export const selectionKey: Record<PickRef["kind"], SelectionKey> = { node: "nodes", frame: "frames", link: "links", area: "areas" };

/** Builds a selection with `f` for each kind. */
const mapSelection = (f: (key: SelectionKey) => Id[]): Selection =>
  Object.fromEntries(SELECTION_KEYS.map((k) => [k, f(k)])) as unknown as Selection;

/** A full selection from a partial one (missing kinds = none). */
export const fullSelection = (o: Partial<Selection>): Selection => mapSelection((k) => o[k] ?? []);

/** Keeps the ids that `keep` accepts. */
function filterSelection(sel: Selection, keep: (key: SelectionKey, id: Id) => boolean): Selection {
  return mapSelection((k) => sel[k].filter((id) => keep(k, id)));
}

export const selectionCount = (o: Selection) => SELECTION_KEYS.reduce((n, k) => n + o[k].length, 0);

export interface SelectionSlice {
  selection: Selection;
  hover: PickRef | null;
  /** Objects to point out, e.g. the joint named in an "unstable" error. */
  highlight: Selection;
  /** Objects hidden in the views (kept in the model file, `gui.hidden`). */
  hidden: Selection;
  /** The hidden objects before the last change of what is shown (Restore Previous Visibility). */
  prevHidden: Selection;
  /** One story / All stories: with all stories, a click in the views selects the objects of the same label on every story. */
  allStories: boolean;
  setAllStories(on: boolean): void;
  select(picks: PickRef[], mode: "replace" | "add" | "toggle" | "remove"): void;
  clearSelection(): void;
  setHover(h: PickRef | null): void;
  /** Hides objects (they leave the selection too). */
  hide(objects: Partial<Selection>): void;
  show(objects: Partial<Selection>): void;
  showAll(): void;
  /** Hides every joint, member and link except these. */
  showOnly(objects: Partial<Selection>): void;
  /** Shows what is hidden and hides what is shown. */
  invertVisibility(): void;
  /** Goes back to what was shown before the last show or hide (a second time goes forward again). */
  restoreVisibility(): void;
  deselect(objects: Partial<Selection>): void;
  setHighlight(h: Partial<Selection>): void;
}

const emptySelection: Selection = fullSelection({});

export const createSelectionSlice: SliceCreator<SelectionSlice> = (set, get) => ({
    selection: emptySelection,
    hover: null,
    highlight: emptySelection,
    hidden: emptySelection,
    prevHidden: emptySelection,
    allStories: false,

    select(picks, mode) {
      const s = get();
      const cur = mode === "replace" ? emptySelection : s.selection;
      const sets = Object.fromEntries(SELECTION_KEYS.map((k) => [k, new Set(cur[k])])) as Record<SelectionKey, Set<Id>>;
      // Hidden objects, and objects of a type not drawn (View > Set Display Options), cannot be selected.
      const types = s.display.options.hiddenTypes;
      const out = filteredOut(s.model, types);
      const typeOut: Record<SelectionKey, (id: Id) => boolean> = {
        nodes: () => types.includes("joint"),
        links: () => types.includes("link"),
        frames: (id) => out.frames.has(id),
        areas: (id) => out.areas.has(id),
      };
      for (const p of picks) {
        const key = selectionKey[p.kind];
        if (s.hidden[key].includes(p.id) || typeOut[key](p.id)) continue;
        if (mode === "remove" || (mode === "toggle" && sets[key].has(p.id))) sets[key].delete(p.id);
        else sets[key].add(p.id);
      }
      set({ selection: mapSelection((k) => [...sets[k]]) });
    },

    setAllStories(on) {
      set({ allStories: on });
    },

    clearSelection() {
      set({ selection: emptySelection });
    },

    setHover(hover) {
      const h = get().hover;
      if (h?.kind === hover?.kind && h?.id === hover?.id) return;
      set({ hover });
    },

    hide(objects) {
      const s = get();
      const o = fullSelection(objects);
      const sets = Object.fromEntries(SELECTION_KEYS.map((k) => [k, new Set([...s.hidden[k], ...o[k]])])) as Record<SelectionKey, Set<Id>>;
      set({
        hidden: mapSelection((k) => [...sets[k]]),
        prevHidden: s.hidden,
        selection: filterSelection(s.selection, (k, id) => !sets[k].has(id)),
        memberPanel: s.memberPanel && (sets.frames.has(s.memberPanel) || sets.links.has(s.memberPanel)) ? null : s.memberPanel,
      });
    },

    show(objects) {
      const s = get();
      const o = fullSelection(objects);
      set({ hidden: filterSelection(s.hidden, (k, id) => !o[k].includes(id)), prevHidden: s.hidden });
    },

    showAll() {
      set({ hidden: emptySelection, prevHidden: get().hidden });
    },

    showOnly(objects) {
      const s = get();
      const o = fullSelection(objects);
      const keepNodes = new Set(o.nodes);
      const keepFrames = new Set(o.frames);
      const keepLinks = new Set(o.links);
      const keepAreas = new Set(o.areas);
      // Keep the joints of the members, links and areas shown, so they stay connected on screen.
      for (const e of s.model.frames) if (keepFrames.has(e.id)) e.nodes.forEach((n) => keepNodes.add(n));
      for (const l of s.model.links) if (keepLinks.has(l.id)) l.nodes.forEach((n) => keepNodes.add(n));
      for (const a of s.model.areas) if (keepAreas.has(a.id)) a.nodes.forEach((n) => keepNodes.add(n));
      get().showAll();
      get().hide({
        nodes: s.model.nodes.map((n) => n.id).filter((n) => !keepNodes.has(n)),
        frames: s.model.frames.map((e) => e.id).filter((e) => !keepFrames.has(e)),
        links: s.model.links.map((l) => l.id).filter((l) => !keepLinks.has(l)),
        areas: s.model.areas.map((a) => a.id).filter((a) => !keepAreas.has(a)),
      });
      set({ prevHidden: s.hidden });
    },

    invertVisibility() {
      const s = get();
      const m = s.model;
      const all: Selection = { nodes: m.nodes.map((n) => n.id), frames: m.frames.map((e) => e.id), links: m.links.map((l) => l.id), areas: m.areas.map((a) => a.id) };
      const before = Object.fromEntries(SELECTION_KEYS.map((k) => [k, new Set(s.hidden[k])])) as Record<SelectionKey, Set<Id>>;
      get().showAll();
      get().hide(filterSelection(all, (k, id) => !before[k].has(id)));
      set({ prevHidden: s.hidden });
    },

    restoreVisibility() {
      const s = get();
      const m = s.model;
      const ids: Record<SelectionKey, Set<Id>> = { nodes: new Set(m.nodes.map((n) => n.id)), frames: new Set(m.frames.map((e) => e.id)), links: new Set(m.links.map((l) => l.id)), areas: new Set(m.areas.map((a) => a.id)) };
      const back = filterSelection(s.prevHidden, (k, id) => ids[k].has(id));
      const gone = Object.fromEntries(SELECTION_KEYS.map((k) => [k, new Set(back[k])])) as Record<SelectionKey, Set<Id>>;
      set({ hidden: back, prevHidden: s.hidden, selection: filterSelection(s.selection, (k, id) => !gone[k].has(id)) });
    },

    deselect(objects) {
      const s = get();
      const o = fullSelection(objects);
      set({ selection: filterSelection(s.selection, (k, id) => !o[k].includes(id)) });
    },

    setHighlight(highlight) {
      set({ highlight: fullSelection(highlight) });
    },
});

export { emptySelection, filterSelection };
