import type { EditOptions } from "../state/slices/document";
import type { Model } from "../model/types";
import { useStore } from "../state/store";

type Affects = "analysis" | "display";
type Edit = (fn: (m: Model) => Model, keepSelection?: boolean, options?: EditOptions) => boolean;

/** The command's classification determines whether its edits keep results. */
export function defineCommand<Args extends unknown[], Result>(
  affects: Affects,
  run: (edit: Edit, ...args: Args) => Result,
) {
  const edit: Edit = (fn, keepSelection, options) =>
    useStore.getState().edit(fn, keepSelection, affects === "display", options);
  return Object.assign((...args: Args) => run(edit, ...args), { affects });
}
