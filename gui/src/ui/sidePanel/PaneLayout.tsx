// Left panel: drawing properties, the selection (one object: its assignments and loads) and results display options.

import { useRef, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";

import { t } from "../../i18n";
import { DEFAULT_PREFS, DEFAULT_SHARES, PANEL_WIDTH, PANES, SPLIT, clampPanelWidth, clampSplit, usePrefs, type PaneName } from "../../state/prefs";
import { useStore } from "../../state/store";
import { HelpButton } from "../Dialog";
import { Explorer } from "../Explorer";
import { PropertiesPanel } from "./PropertiesPanel";
import { ResultsTab } from "./ResultsTab";

/**
 * The left panel's right edge: drag it to make the panel wider or narrower (arrow keys too; double-click
 * goes back to the default width). The width is kept on this computer.
 */
function PanelResizer() {
  const width = usePrefs((p) => p.panelWidth);
  const setWidth = (w: number) => usePrefs.getState().set({ panelWidth: clampPanelWidth(w) });
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const start = e.clientX;
    const from = usePrefs.getState().panelWidth;
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const move = (ev: globalThis.PointerEvent) => setWidth(from + ev.clientX - start);
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    e.stopPropagation();
    setWidth(width + (e.key === "ArrowRight" ? 20 : -20));
  };
  return (
    <div
      className="side-resizer"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("side.resize")}
      aria-valuenow={width}
      aria-valuemin={PANEL_WIDTH.min}
      aria-valuemax={PANEL_WIDTH.max}
      tabIndex={0}
      title={t("side.resizeTitle")}
      onPointerDown={onPointerDown}
      onDoubleClick={() => setWidth(DEFAULT_PREFS.panelWidth)}
      onKeyDown={onKeyDown}
    />
  );
}

/**
 * The line between two stacked panes (or a pane and the tabs): drag it up or down (arrow keys too; double-click
 * goes back to the default split). The panes' shares are kept on this computer.
 */
function SplitResizer({ above, below }: { above: string; below: string }) {
  const shares = usePrefs((p) => p.paneShares);
  const a = shares[above] ?? DEFAULT_SHARES[above];
  const b = shares[below] ?? DEFAULT_SHARES[below];
  const f = a / (a + b);
  const setSplit = (x: number) => {
    const s = usePrefs.getState().paneShares;
    const sum = (s[above] ?? DEFAULT_SHARES[above]) + (s[below] ?? DEFAULT_SHARES[below]);
    const k = clampSplit(x);
    usePrefs.getState().set({ paneShares: { ...s, [above]: sum * k, [below]: sum * (1 - k) } });
  };
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    const top = (el.previousElementSibling as HTMLElement).getBoundingClientRect().top;
    const bottom = (el.nextElementSibling as HTMLElement).getBoundingClientRect().bottom;
    el.setPointerCapture(e.pointerId);
    const move = (ev: globalThis.PointerEvent) => setSplit((ev.clientY - top) / Math.max(bottom - top, 1));
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    e.stopPropagation();
    setSplit(f + (e.key === "ArrowDown" ? 0.05 : -0.05));
  };
  const label =
    above === "model" && below === "properties" ? t("side.split") : t("side.splitPanes", { above: paneTitle(above), below: paneTitle(below) });
  return (
    <div
      className="split-resizer"
      role="separator"
      aria-orientation="horizontal"
      aria-label={label}
      aria-valuenow={Math.round(f * 100)}
      aria-valuemin={SPLIT.min * 100}
      aria-valuemax={SPLIT.max * 100}
      tabIndex={0}
      title={t("side.splitTitle")}
      onPointerDown={onPointerDown}
      onDoubleClick={() => {
        const s = usePrefs.getState().paneShares;
        usePrefs.getState().set({ paneShares: { ...s, [above]: DEFAULT_SHARES[above], [below]: DEFAULT_SHARES[below] } });
      }}
      onKeyDown={onKeyDown}
    />
  );
}

/** A pane's name in the panel ("tabs": the tabs' place, named by the tab shown). */
function paneTitle(pane: string): string {
  return pane === "model" ? t("side.model") : pane === "properties" ? t("side.properties") : pane === "results" ? t("side.resultsTab") : t("side.tabs");
}

/** Every pane as a tab, or every pane stacked (the explorer above the properties). */
function LayoutButton() {
  const allTabs = usePrefs((p) => p.paneTabs.length === PANES.length);
  const label = t(allTabs ? "side.layoutStacked" : "side.layoutTabs");
  return (
    <button className="side-layout" aria-label={label} title={label} onClick={() => usePrefs.getState().set({ paneTabs: allTabs ? [] : [...PANES] })}>
      {allTabs ? "☰" : "⧉"}
    </button>
  );
}

/** Moves a pane from the stack to the tabs, or back. */
function MoveButton({ pane }: { pane: PaneName }) {
  const tabbed = usePrefs((p) => p.paneTabs.includes(pane));
  const label = t(tabbed ? "side.toStack" : "side.toTabs", { pane: paneTitle(pane) });
  return (
    <button
      className="icon-button side-move"
      aria-label={label}
      title={label}
      onClick={() => {
        const { paneTabs, panesFolded } = usePrefs.getState();
        if (tabbed) usePrefs.getState().set({ paneTabs: paneTabs.filter((p) => p !== pane), panesFolded: panesFolded.filter((p) => p !== pane) });
        else {
          usePrefs.getState().set({ paneTabs: PANES.filter((p) => p === pane || paneTabs.includes(p)) });
          useStore.getState().setLeftTab(pane);
        }
      }}
    >
      {tabbed ? "⤒" : "⇥"}
    </button>
  );
}

/** The button that folds a pane of the stacked panel to its header, or opens it again. */
function FoldButton({ pane, label }: { pane: string; label: string }) {
  const folded = usePrefs((p) => p.panesFolded.includes(pane));
  const name = t(folded ? "side.unfoldPane" : "side.foldPane", { pane: label });
  return (
    <button
      className="icon-button pane-fold"
      aria-label={name}
      title={name}
      aria-expanded={!folded}
      onClick={() => {
        const list = usePrefs.getState().panesFolded;
        usePrefs.getState().set({ panesFolded: folded ? list.filter((x) => x !== pane) : [...list, pane] });
      }}
    >
      {folded ? "▸" : "▾"}
    </button>
  );
}

/** The button that hides the left panel. */
function HidePanelButton() {
  return (
    <button className="icon-button panel-hide" aria-label={t("side.hidePanel")} title={t("side.hidePanel")} onClick={() => usePrefs.getState().set({ panelHidden: true })}>
      ‹
    </button>
  );
}

/** A pane's contents. */
function PaneBody({ pane }: { pane: PaneName }) {
  return pane === "model" ? <Explorer /> : pane === "results" ? <ResultsTab /> : <PropertiesPanel />;
}

/**
 * Left panel: the model explorer, the properties of the current tool, selection and results, and the results
 * tree. Each pane is stacked (top to bottom, each folding to its header, the lines between them dragged) or a
 * tab; the tabs share one place below the stacked panes (the whole panel when every pane is a tab).
 */
export function SidePanel() {
  const tab = useStore((s) => s.leftTab);
  const setTab = useStore((s) => s.setLeftTab);
  const width = usePrefs((p) => p.panelWidth);
  const tabs = usePrefs((p) => p.paneTabs);
  const shares = usePrefs((p) => p.paneShares);
  const hidden = usePrefs((p) => p.panelHidden);
  const folded = usePrefs((p) => p.panesFolded);
  usePrefs((p) => p.paneFloat);
  if (hidden) {
    return (
      <aside className="side-panel-strip">
        <button className="icon-button" aria-label={t("side.showPanel")} title={t("side.showPanel")} onClick={() => usePrefs.getState().set({ panelHidden: false })}>
          ›
        </button>
      </aside>
    );
  }
  const floats = usePrefs.getState().paneFloat;
  const stacked = PANES.filter((p) => !tabs.includes(p) && !floats.includes(p));
  const tabbed = PANES.filter((p) => tabs.includes(p) && !floats.includes(p));
  const floating = floats.filter((p): p is PaneName => (PANES as readonly string[]).includes(p)).map((p) => <FloatingPane key={p} pane={p} />);
  const active: PaneName = tabbed.includes(tab) ? tab : tabbed[0];
  const share = (key: string) => shares[key] ?? DEFAULT_SHARES[key];
  const tabArea = tabbed.length > 0 && (
    <section className="side-pane tab-area" aria-label={paneTitle(active)} key="tabs" style={{ flexGrow: stacked.every((p) => folded.includes(p)) ? 1 : share("tabs") }}>
      <div className="side-tabs-strip">
        {!stacked.length && <HidePanelButton />}
        <div className="tabs side-tabs vertical" role="tablist" aria-orientation="vertical">
          {tabbed.map((p) => (
            <button key={p} role="tab" aria-selected={active === p} className={active === p ? "tab active" : "tab"} onClick={() => setTab(p)}>
              {paneTitle(p)}
            </button>
          ))}
        </div>
        {!stacked.includes("properties") && <HelpButton />}
        {!stacked.length && <LayoutButton />}
        <FloatButton pane={active} />
        {stacked.length > 0 && <MoveButton pane={active} />}
      </div>
      <div className="side-tab-body">
        <PaneBody pane={active} />
      </div>
    </section>
  );
  if (!stacked.length && !tabbed.length) {
    return (
      <>
        <aside className="side-panel stacked" style={{ width }}>
          <div className="side-pane-head">
            <h2>{t("side.allFloat")}</h2>
            <HidePanelButton />
          </div>
        </aside>
        <PanelResizer />
        {floating}
      </>
    );
  }
  if (!stacked.length) {
    return (
      <>
        <aside className="side-panel tabbed" style={{ width }}>
          {tabArea}
        </aside>
        <PanelResizer />
        {floating}
      </>
    );
  }
  // The places top to bottom, and the lines between open neighbours.
  const places: string[] = [...stacked, ...(tabbed.length ? ["tabs"] : [])];
  const open = (key: string) => key === "tabs" || !folded.includes(key);
  const items: ReactNode[] = [];
  places.forEach((key, i) => {
    if (i > 0 && open(key) && open(places[i - 1])) items.push(<SplitResizer key={`split-${key}`} above={places[i - 1]} below={key} />);
    if (key === "tabs") {
      items.push(tabArea);
      return;
    }
    const pane = key as PaneName;
    const isFolded = folded.includes(pane);
    const anyOpen = places.some((k) => k !== pane && open(k));
    items.push(
      <section
        key={pane}
        className={isFolded ? "side-pane folded" : "side-pane"}
        aria-label={paneTitle(pane)}
        style={{ flexGrow: isFolded ? 0 : anyOpen ? share(pane) : 1 }}
      >
        <div className="side-pane-head">
          <FoldButton pane={pane} label={paneTitle(pane)} />
          <h2>{paneTitle(pane)}</h2>
          <span className="side-pane-tools">
            {pane === "properties" && <HelpButton />}
            <FloatButton pane={pane} />
            <MoveButton pane={pane} />
            {i === 0 && <LayoutButton />}
            {i === 0 && <HidePanelButton />}
          </span>
        </div>
        {!isFolded && (
          <div className="side-pane-body">
            <PaneBody pane={pane} />
          </div>
        )}
      </section>,
    );
  });
  return (
    <>
      <aside className="side-panel stacked" style={{ width }}>
        {items}
      </aside>
      <PanelResizer />
      {floating}
    </>
  );
}

/** Takes a pane out of the side panel into a window of its own. */
function FloatButton({ pane }: { pane: PaneName }) {
  const label = t("side.float", { pane: paneTitle(pane) });
  return (
    <button
      className="icon-button side-float"
      aria-label={label}
      title={label}
      onClick={() => {
        const { paneFloat, paneBoxes, panelWidth } = usePrefs.getState();
        const box = paneBoxes[pane] ?? { x: panelWidth + 60 + 24 * paneFloat.length, y: 140 + 24 * paneFloat.length, w: 300, h: 440 };
        usePrefs.getState().set({ paneFloat: [...paneFloat.filter((p) => p !== pane), pane], paneBoxes: { ...paneBoxes, [pane]: box } });
      }}
    >
      ⧉
    </button>
  );
}

/** A pane in a window of its own: moved by its title bar, resized by its corner; Dock puts it back in the panel. */
function FloatingPane({ pane }: { pane: PaneName }) {
  const box = usePrefs((p) => p.paneBoxes[pane]) ?? { x: 300, y: 140, w: 300, h: 440 };
  const ref = useRef<HTMLElement>(null);
  const save = (patch: Partial<typeof box>) => {
    const boxes = usePrefs.getState().paneBoxes;
    usePrefs.getState().set({ paneBoxes: { ...boxes, [pane]: { ...box, ...boxes[pane], ...patch } } });
  };
  const onTitleDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    const [sx, sy] = [e.clientX - box.x, e.clientY - box.y];
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const move = (ev: globalThis.PointerEvent) =>
      save({ x: Math.min(Math.max(ev.clientX - sx, 40 - box.w), window.innerWidth - 40), y: Math.min(Math.max(ev.clientY - sy, 0), window.innerHeight - 30) });
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  // The size the corner was dragged to, kept with the preferences.
  const onResized = () => {
    const el = ref.current;
    if (!el) return;
    const w = Math.round(el.offsetWidth);
    const h = Math.round(el.offsetHeight);
    if (w !== box.w || h !== box.h) save({ w, h });
  };
  return (
    <section ref={ref} className="floating-pane" aria-label={paneTitle(pane)} style={{ left: box.x, top: box.y, width: box.w, height: box.h }} onPointerUp={onResized}>
      <div className="side-pane-head floating-pane-head" onPointerDown={onTitleDown}>
        <h2>{paneTitle(pane)}</h2>
        <span className="side-pane-tools">
          {pane === "properties" && <HelpButton />}
          <button
            className="icon-button"
            aria-label={t("side.dock", { pane: paneTitle(pane) })}
            title={t("side.dock", { pane: paneTitle(pane) })}
            onClick={() => usePrefs.getState().set({ paneFloat: usePrefs.getState().paneFloat.filter((p) => p !== pane) })}
          >
            ⇤
          </button>
        </span>
      </div>
      <div className="side-pane-body">
        <PaneBody pane={pane} />
      </div>
    </section>
  );
}
