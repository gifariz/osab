import { gridOf } from "../../model/ops";
import type { Model } from "../../model/types";
import type { SliceCreator } from "../store";

export type ViewKind = "3d" | "plan" | "elev-xz" | "elev-yz";

/** Which view: 3D, plan at z = at, elevation X-Z at y = at, or elevation Y-Z at x = at. */
export interface ViewSpec {
  kind: ViewKind;
  at: number;
}

export interface ViewsSlice {
  view: ViewSpec;
  /** Every view of the model (several side by side, or as tabs); `view` is the active one's. */
  views: ViewSpec[];
  activeView: number;
  /** Several views: side by side, or one at a time as tabs. */
  viewLayout: "side" | "tabs";
  setView(view: ViewSpec): void;
  /** Makes a view the active one (the toolbar's view buttons and PgUp / PgDn act on it). */
  setActiveView(i: number): void;
  /** Adds a view (a 3D view; at most four) and makes it the active one. */
  addView(): void;
  /** Closes a view (the last one stays). */
  closeView(i: number): void;
  setViewLayout(layout: "side" | "tabs"): void;
}

/** The view a model opens in: the X-Z elevation for plane-frame models, 3D otherwise. */
export function defaultView(m: Model): ViewSpec {
  if (m.dimension === "2D") return { kind: "elev-xz", at: m.nodes[0]?.y ?? gridOf(m).y[0]?.coord ?? 0 };
  if (m.dimension === "grid") return { kind: "plan", at: m.nodes[0]?.z ?? gridOf(m).stories.at(-1)?.z ?? 0 };
  return { kind: "3d", at: 0 };
}

export const createViewsSlice = (model: Model): SliceCreator<ViewsSlice> => (set, get) => ({
    view: defaultView(model),
    views: [defaultView(model)],
    activeView: 0,
    viewLayout: "side",

    setView(view) {
      const views = [...get().views];
      views[get().activeView] = view;
      set({ view, views });
    },

    setActiveView(i) {
      const v = get().views[i];
      if (v && i !== get().activeView) set({ activeView: i, view: v });
    },

    addView() {
      const views = get().views;
      if (views.length >= 4) return;
      const v: ViewSpec = { kind: "3d", at: 0 };
      set({ views: [...views, v], activeView: views.length, view: v });
    },

    closeView(i) {
      const views = get().views.filter((_, k) => k !== i);
      if (!views.length) return;
      const active = Math.min(get().activeView > i ? get().activeView - 1 : get().activeView, views.length - 1);
      set({ views, activeView: active, view: views[active] });
    },

    setViewLayout(viewLayout) {
      set({ viewLayout });
    },
});
