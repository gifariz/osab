// App state: the model (with undo), selection, tools, view, results and open dialogs.
// Model edits go through `edit`, which records undo, marks the file changed, brings the objects' labels
// up to date and clears results.

import { create } from "zustand";
import type { PickRef } from "../scene/types";

import type { StoreApi } from "zustand";
import { createDisplaySlice, type DisplaySlice } from "./slices/display";
import { createDocumentSlice, startModel, type DocumentSlice } from "./slices/document";
import { createResultsSlice, type ResultsSlice } from "./slices/results";
import { createSelectionSlice, type SelectionSlice } from "./slices/selection";
import { createToolsSlice, type ToolsSlice } from "./slices/tools";
import { createViewsSlice, type ViewsSlice } from "./slices/views";
import { createWindowsSlice, type WindowsSlice } from "./slices/windows";

export type { PickRef };
export type { Display, DisplayMode, LoadTypes } from "./slices/display";
export { startModel, UNDO_LIMIT } from "./slices/document";
export { fullSelection, selectionCount, selectionKey, SELECTION_KEYS } from "./slices/selection";
export type { Selection, SelectionKey } from "./slices/selection";
export type { DrawProps, PointPick, Tool } from "./slices/tools";
export { defaultView } from "./slices/views";
export type { ViewKind, ViewSpec } from "./slices/views";
export type { DialogName, Notice } from "./slices/windows";

export type Store = DocumentSlice & SelectionSlice & ToolsSlice & ViewsSlice & DisplaySlice & ResultsSlice & WindowsSlice;

export type SliceCreator<Slice> = (set: StoreApi<Store>["setState"], get: StoreApi<Store>["getState"]) => Slice;

export const useStore = create<Store>()((set, get) => {
  const model = startModel();
  return {
    ...createDocumentSlice(model)(set, get),
    ...createSelectionSlice(set, get),
    ...createToolsSlice(model)(set, get),
    ...createViewsSlice(model)(set, get),
    ...createDisplaySlice(set, get),
    ...createResultsSlice(set, get),
    ...createWindowsSlice(set, get),
  };
});
