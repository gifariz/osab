import { setNotRun } from "../model/ops";
import { withUnits } from "../model/ops/settings";
import type { Id } from "../model/types";
import type { UnitSystem } from "../units/units";
import { defineCommand } from "./command";

/** Display units: saved in the model file, but not an edit (no undo, results stay). */
export const setUnitSystem = defineCommand("display", (edit, system: UnitSystem): void => {
  edit((m) => withUnits(m, system), undefined, { undo: false });
});

/** The cases set not to run (Analyze > Load Cases to Run): saved in the model file, but not an edit (no undo, results stay). */
export const setRunFlags = defineCommand("display", (edit, notRun: Id[]) =>
  edit((m) => {
    const model = setNotRun(m, notRun);
    return JSON.stringify(model.not_run ?? []) !== JSON.stringify(m.not_run ?? []) ? model : m;
  }, undefined, { undo: false }),
);
