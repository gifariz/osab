// What File > Import and File > Export hand to their windows: the model read (shown only after its report) and
// the report of the last export.

import { create } from "zustand";
import type { ConvertReport, ImportedFile } from "../ipc/backend";

export const useConvert = create<{
  imported: ImportedFile | null;
  exported: { name: string; report: ConvertReport } | null;
}>(() => ({ imported: null, exported: null }));
