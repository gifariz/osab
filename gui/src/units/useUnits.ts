// The open model's display units, for React components (pure helpers in ./display).

import { useMemo } from "react";

import { useStore } from "../state/store";
import { unitFormat, type UnitFormat } from "./format";
import { unitSystemOf } from "./units";

/** The display units of the open model. */
export function useUnits(): UnitFormat {
  const system = useStore((s) => unitSystemOf(s.model.gui?.units));
  return useMemo(() => unitFormat(system), [system]);
}
