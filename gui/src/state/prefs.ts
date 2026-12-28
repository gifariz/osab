// App preferences, kept on this computer (browser storage of the app window), not in model files.

import { readExportSettings, type ExportSettings } from "../model/animationExport";
import type { MaterialRegion } from "../model/ops";
import { unitSystemOf, type UnitSystem } from "../units/units";
import { create } from "zustand";

import { setLang, type Lang } from "../i18n";
import { DEFAULT_DRAW_SIZES, type DrawSizes } from "../viewport/Viewport";

export type ThemeChoice = "system" | "light" | "dark";
export type Theme = "light" | "dark";

export interface Prefs {
  /** Drawing snap step in mm: free points in plan and elevation views are rounded to it. */
  snapMm: number;
  /** UI language. */
  lang: Lang;
  /** Colour theme of the window and the views ("system" follows Windows; light by default). */
  theme: ThemeChoice;
  /** Width of the left panel (Model / Properties), px. */
  panelWidth: number;
  /** The left panel's panes ("model", "properties", "results") shown as tabs, one at a time; the others are
   * stacked one above the other (all stacked by default). */
  paneTabs: string[];
  /** The panes' shares of the panel's height when stacked, by pane ("tabs": the tabs' place). */
  paneShares: Record<string, number>;
  /** Sizes of texts, joint dots, lines and symbols in the views (px). */
  sizes: DrawSizes;
  /** Keep the results worked out after a run (member and shell forces, story results) with the results (on), or in memory only. */
  storeDerived: boolean;
  /** A deformed shape (or a mode shape) is drawn over the faint wire of the undeformed model (on), or alone (the default). */
  showUndeformed: boolean;
  /** Frames of a deformed or mode shape drawn as cubic curves from their ends' displacements and rotations (off: straight lines). */
  cubicCurve: boolean;
  /** Toolbar buttons show their texts next to their icons (off: icons only). */
  toolbarTexts: boolean;
  /** Toolbar groups not shown, and groups shrunk to their first (or active) button. */
  toolbarHidden: string[];
  toolbarShrunk: string[];
  /** The left panel is hidden (a narrow strip with a button brings it back). */
  panelHidden: boolean;
  /** Stacked panes folded to their header ("model", "properties", "results"). */
  panesFolded: string[];
  /** What drawing snaps to: grid crossings, joints, members' midpoints; `only`: no free points (snaps only). */
  snaps: { grid: boolean; joints: boolean; midpoints: boolean; only: boolean };
  /** Panes out of the side panel, each in a window of its own, and where those windows are (px). */
  paneFloat: string[];
  paneBoxes: Record<string, { x: number; y: number; w: number; h: number }>;
  /** File > New Model's saved user defaults (Use Saved User Default Settings); missing: none saved yet. */
  modelDefaults?: { units: UnitSystem; region: MaterialRegion };
  /** Show values on member force diagrams and shell contours: off until the user ticks it (kept). */
  showValues: boolean;
  /** Display > Export Animation's last settings; missing: the defaults. */
  animationExport?: ExportSettings;
  /** Desktop analysis: write a direct-history restart point at most every N minutes (null: off, as the CLI). */
  restartEveryMin: number | null;
}

/** The left panel's panes, top to bottom when stacked. */
export const PANES = ["model", "properties", "results"] as const;
export type PaneName = (typeof PANES)[number];

/** The panes' default shares of the panel's height when stacked. */
export const DEFAULT_SHARES: Record<string, number> = { model: 0.4, properties: 0.3, results: 0.3, tabs: 0.6 };
export const DEFAULT_PREFS: Prefs = { snapMm: 0.1, lang: "en", theme: "light", panelWidth: 250, paneTabs: [], paneShares: DEFAULT_SHARES, sizes: DEFAULT_DRAW_SIZES, storeDerived: true, showUndeformed: false, cubicCurve: false, showValues: false, toolbarTexts: true, toolbarHidden: [], toolbarShrunk: [], panelHidden: false, panesFolded: [], paneFloat: [], paneBoxes: {}, snaps: { grid: true, joints: true, midpoints: false, only: false }, restartEveryMin: null };

/** Allowed sizes, px: texts, joint dots, lines, symbols. */
export const SIZE_LIMITS = { text: [6, 40], joint: [1, 30], line: [1, 10], symbol: [6, 80] } as const;

/** Sizes read from storage or a dialog: each a number within its limits, the smallest text not above the largest; else null. */
export function checkSizes(s: { text: number[]; joint: number; line: number; symbol: number }): DrawSizes | null {
  const within = (v: number, [lo, hi]: readonly [number, number]) => Number.isFinite(v) && v >= lo && v <= hi;
  const pair = (p: number[], lim: readonly [number, number]) => p.length === 2 && within(p[0], lim) && within(p[1], lim) && p[0] <= p[1];
  if (!pair(s.text, SIZE_LIMITS.text) || !within(s.joint, SIZE_LIMITS.joint) || !within(s.line, SIZE_LIMITS.line) || !within(s.symbol, SIZE_LIMITS.symbol)) return null;
  return { text: [s.text[0], s.text[1]], joint: s.joint, line: s.line, symbol: s.symbol };
}

function readSizes(raw: unknown): DrawSizes {
  const r = (raw ?? {}) as Record<string, unknown>;
  const nums = (v: unknown) => (Array.isArray(v) ? v.map(Number) : []);
  return checkSizes({ text: nums(r.text), joint: Number(r.joint), line: Number(r.line), symbol: Number(r.symbol) }) ?? DEFAULT_DRAW_SIZES;
}
/** Limits of the left panel's width, px. */
export const PANEL_WIDTH = { min: 180, max: 600 };
export const clampPanelWidth = (w: number) => Math.round(Math.min(PANEL_WIDTH.max, Math.max(PANEL_WIDTH.min, w)));
/** Limits of one pane's part of two neighbours' height when the line between them is dragged. */
export const SPLIT = { min: 0.1, max: 0.9 };
export const clampSplit = (f: number) => Math.round(Math.min(SPLIT.max, Math.max(SPLIT.min, f)) * 1000) / 1000;

/** The panes shown as tabs, from a file of preferences (an older one's "tabs" layout: every pane). */
function readTabs(raw: { paneTabs?: unknown; panelLayout?: unknown }): string[] {
  if (Array.isArray(raw.paneTabs)) return raw.paneTabs.map(String).filter((p) => (PANES as readonly string[]).includes(p));
  return raw.panelLayout === "tabs" ? [...PANES] : [];
}

/** The panes' shares, from a file of preferences (an older one's explorer share: the model's and the properties'). */
function readShares(raw: { paneShares?: unknown; explorerShare?: unknown }): Record<string, number> {
  const out = { ...DEFAULT_SHARES };
  const old = Number(raw.explorerShare);
  if (old > 0 && old < 1) Object.assign(out, { model: old, properties: 1 - old });
  if (raw.paneShares && typeof raw.paneShares === "object") {
    for (const [k, v] of Object.entries(raw.paneShares as Record<string, unknown>)) if (Number(v) > 0) out[k] = Number(v);
  }
  return out;
}
const KEY = "osab.prefs";
/**
 * The version of the saved preferences. Before 2 the theme's default was "system" (Same as Windows) and every save
 * stored it, so a "system" saved then is most likely that old default: it reads as the light theme now;
 * "system" chosen again in Preferences is kept (saved with version 2). Before 3 the undeformed
 * model was shown by default and saved with every save: a "shown" saved then reads as the new default (hidden);
 * one chosen again is kept (saved with version 3).
 */
export const PREFS_VERSION = 3;

/** The version a saved set of preferences was written with (0: before versions). */
const versionOf = (raw: { v?: unknown }) => (typeof raw.v === "number" ? raw.v : 0);

/** The saved "show the undeformed model" choice: as saved since version 3, else the default (hidden). */
export function readShowUndeformed(raw: { showUndeformed?: unknown; v?: unknown }): boolean {
  return versionOf(raw) >= 3 && typeof raw.showUndeformed === "boolean" ? raw.showUndeformed : DEFAULT_PREFS.showUndeformed;
}

/** The saved theme choice: dark, or "system" saved since version 2; anything else is the default (light). */
export function readTheme(raw: { theme?: unknown; v?: unknown }): ThemeChoice {
  return raw.theme === "dark" || (raw.theme === "system" && versionOf(raw) >= 2) ? raw.theme : DEFAULT_PREFS.theme;
}

function load(): Prefs {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const snapMm = Number(raw.snapMm);
    const panelWidth = Number(raw.panelWidth);
    return {
      snapMm: snapMm > 0 ? snapMm : DEFAULT_PREFS.snapMm,
      lang: raw.lang === "id" ? "id" : "en",
      theme: readTheme(raw),
      panelWidth: panelWidth > 0 ? clampPanelWidth(panelWidth) : DEFAULT_PREFS.panelWidth,
      paneTabs: readTabs(raw),
      paneShares: readShares(raw),
      sizes: readSizes(raw.sizes),
      storeDerived: raw.storeDerived !== false,
      showUndeformed: readShowUndeformed(raw),
      cubicCurve: raw.cubicCurve === true,
      showValues: raw.showValues === true,
      toolbarTexts: raw.toolbarTexts !== false,
      toolbarHidden: Array.isArray(raw.toolbarHidden) ? raw.toolbarHidden.map(String) : [],
      toolbarShrunk: Array.isArray(raw.toolbarShrunk) ? raw.toolbarShrunk.map(String) : [],
      panelHidden: raw.panelHidden === true,
      panesFolded: Array.isArray(raw.panesFolded) ? raw.panesFolded.map(String) : DEFAULT_PREFS.panesFolded,
      paneFloat: Array.isArray(raw.paneFloat) ? raw.paneFloat.map(String).filter((p: string) => (PANES as readonly string[]).includes(p)) : [],
      paneBoxes: raw.paneBoxes && typeof raw.paneBoxes === "object" ? raw.paneBoxes : {},
      snaps: { ...DEFAULT_PREFS.snaps, ...(raw.snaps && typeof raw.snaps === "object" ? raw.snaps : {}) },
      ...(raw.animationExport && typeof raw.animationExport === "object" ? { animationExport: readExportSettings(raw.animationExport) } : {}),
      ...(raw.modelDefaults && typeof raw.modelDefaults === "object"
        ? { modelDefaults: { units: unitSystemOf(raw.modelDefaults.units), region: raw.modelDefaults.region === "metric" ? "metric" : "us" } }
        : {}),
      restartEveryMin: typeof raw.restartEveryMin === "number" && Number.isFinite(raw.restartEveryMin) && raw.restartEveryMin > 0 ? raw.restartEveryMin : null,
    };
  } catch {
    return { ...DEFAULT_PREFS };
  }
}

interface PrefsState extends Prefs {
  /** Whether Windows (or the browser) is in dark mode now. */
  systemDark: boolean;
  set(p: Partial<Prefs>): void;
}

const darkQuery = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;

/** The theme in use: the choice, or the system's when the choice is "system". */
export const themeOf = (p: Prefs & { systemDark: boolean }): Theme => (p.theme === "system" ? (p.systemDark ? "dark" : "light") : p.theme);

function applyTheme(theme: Theme) {
  if (typeof document !== "undefined") document.documentElement.dataset.theme = theme;
}

const initial = load();
setLang(initial.lang);

export const usePrefs = create<PrefsState>()((set, get) => ({
  ...initial,
  systemDark: darkQuery?.matches ?? false,
  set(p) {
    if (p.lang) setLang(p.lang);
    set(p);
    applyTheme(themeOf(get()));
    try {
      const { snapMm, lang, theme, panelWidth, paneTabs, paneShares, panesFolded, paneFloat, paneBoxes, snaps, sizes, storeDerived, showUndeformed, cubicCurve, showValues, modelDefaults, animationExport, restartEveryMin } = get();
      localStorage.setItem(KEY, JSON.stringify({ v: PREFS_VERSION, snapMm, lang, theme, panelWidth, paneTabs, paneShares, panesFolded, paneFloat, paneBoxes, snaps, sizes, storeDerived, showUndeformed, cubicCurve, showValues, modelDefaults, animationExport, restartEveryMin }));
    } catch {
      // Storage may be unavailable (private window); the setting then lasts for this session only.
    }
  },
}));

applyTheme(themeOf(usePrefs.getState()));
darkQuery?.addEventListener?.("change", (e) => {
  usePrefs.setState({ systemDark: e.matches });
  applyTheme(themeOf(usePrefs.getState()));
});

/** The theme in use, for components. */
export const useTheme = () => usePrefs((p) => themeOf(p));

/** Snap step in model length units (the app works in metres). */
export const snapStep = (p: Prefs) => p.snapMm / 1000;

/** Opens a pane: its tab when it is a tab (the store's `leftTab`, set by the caller), unfolded when stacked. */
export function unfoldPane(pane: string) {
  const { panesFolded } = usePrefs.getState();
  if (panesFolded.includes(pane)) usePrefs.getState().set({ panesFolded: panesFolded.filter((p) => p !== pane) });
}
