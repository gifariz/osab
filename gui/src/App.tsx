import { viewName } from "./scene/view";
import { useEffect } from "react";

import { confirmDiscard, openFile } from "./actions";
import { t as tr } from "./i18n";
import { exampleOnOpen } from "./demo";
import { backend } from "./ipc/backend";
import { usePrefs } from "./state/prefs";
import { useStore } from "./state/store";
import { commands, keyName, shortcuts } from "./ui/commands";
import { Dialogs } from "./ui/dialogs/Dialogs";
import { MemberDiagram } from "./ui/MemberDiagram";
import { DownloadButton } from "./ui/DownloadButton";
import { MenuBar } from "./ui/MenuBar";
import { SidePanel } from "./ui/SidePanel";
import { StatusBar } from "./ui/StatusBar";
import { Toolbar } from "./ui/Toolbar";
import { ViewportPanel, finishDrawing } from "./ui/ViewportPanel";
import { useHistoryPlayback } from "./ui/historyPlayer";

/** A press outside the windows (the view, the side panel, the menus) makes them inactive; not while points are picked for one. */
function onPointerDown(e: PointerEvent) {
  const s = useStore.getState();
  if (s.windowActive && !s.pick && !(e.target instanceof Element && e.target.closest(".dialog"))) {
    s.deactivateWindows();
    // The keys go to the view now, not to a field of the window.
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused.closest(".dialog")) focused.blur();
  }
}

function onKeyDown(e: KeyboardEvent) {
  const s = useStore.getState();
  const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement;
  // Keys typed in a window are the window's; elsewhere the shortcuts work while windows are open.
  if (s.dialog && e.target instanceof Element && e.target.closest(".dialog")) return;
  if (e.key === "Escape") {
    if (s.chainStart) s.setChainStart(null);
    else if (s.measureStart) s.setMeasureStart(null);
    else if (s.areaCorners.length) s.setAreaCorners([]);
    else if (s.tool !== "select") s.setTool("select");
    else s.clearSelection();
    return;
  }
  if (typing) return;
  if (e.key === "Enter" && (s.chainStart || s.measureStart || s.areaCorners.length)) {
    finishDrawing();
    return;
  }
  const name = shortcuts[keyName(e)];
  if (!name) return;
  e.preventDefault();
  const c = commands[name];
  if (!("enabled" in c) || !c.enabled || c.enabled()) c.run();
}

/** The views of the model: one, several side by side, or tabs (View > Add View, Close View, Views as Tabs). */
function Views() {
  const views = useStore((s) => s.views);
  const active = useStore((s) => s.activeView);
  const layout = useStore((s) => s.viewLayout);
  const model = useStore((s) => s.model);
  if (views.length === 1) return <ViewportPanel index={0} />;
  const label = (i: number) => viewName(model, views[i]);
  const close = (i: number) => (
    <button className="icon-button view-close" aria-label={tr("vw.close", { view: label(i) })} title={tr("vw.close", { view: label(i) })} onClick={() => useStore.getState().closeView(i)}>
      ×
    </button>
  );
  if (layout === "tabs")
    return (
      <div className="views tabs">
        <div className="tabs view-tabs" role="tablist" aria-label={tr("vw.views")}>
          {views.map((_, i) => (
            <span key={i} className={i === active ? "tab active" : "tab"}>
              <button role="tab" aria-selected={i === active} onClick={() => useStore.getState().setActiveView(i)}>
                {label(i)}
              </button>
              {close(i)}
            </span>
          ))}
        </div>
        <ViewportPanel key={active} index={active} />
      </div>
    );
  return (
    <div className="views side">
      {views.map((_, i) => (
        <div key={i} className={i === active ? "view-cell active" : "view-cell"} role="region" aria-label={tr("vw.view", { n: i + 1 })}>
          <div className="view-head" onPointerDown={() => useStore.getState().setActiveView(i)}>
            <span>{label(i)}</span>
            {close(i)}
          </div>
          <ViewportPanel index={i} />
        </div>
      ))}
    </div>
  );
}

function Notice() {
  const notice = useStore((s) => s.notice);
  // While points are picked, clicks go through the hint to the view.
  const picking = useStore((s) => s.pick !== null);
  useEffect(() => {
    if (!notice || notice.sticky || notice.download) return;
    const t = setTimeout(() => useStore.setState({ notice: null }), notice.level === "error" ? 9000 : 4500);
    return () => clearTimeout(t);
  }, [notice]);
  if (!notice) return null;
  return (
    <div className={`notice ${notice.level}`} role="status" style={picking ? { pointerEvents: "none" } : undefined} onClick={() => useStore.setState({ notice: null })}>
      {notice.text}
      {notice.sticky && (
        <button
          className="notice-copy"
          onClick={(e) => {
            // Copy keeps the message on screen; a click elsewhere on it closes it.
            e.stopPropagation();
            void navigator.clipboard?.writeText(notice.text);
          }}
        >
          {tr("crash.copy")}
        </button>
      )}
      {notice.download && <DownloadButton className="notice-download" />}
    </div>
  );
}

// Ask before closing the window with unsaved changes (registered once).
backend.onCloseRequested(() => useStore.getState().dirty, confirmDiscard);
exampleOnOpen();
void backend.resultsSettings(usePrefs.getState().storeDerived);
usePrefs.subscribe((p, before) => {
  if (p.storeDerived !== before.storeDerived) void backend.resultsSettings(p.storeDerived);
});
// A model file the desktop app was started with (double-clicked in the file explorer).
void backend.startupFile().then((path) => {
  if (path) void openFile(path);
});

export function App() {
  const fileName = useStore((s) => s.fileName);
  const dirty = useStore((s) => s.dirty);
  const memberPanel = useStore((s) => s.memberPanel);
  // Re-render everything when the language changes (all text comes from t()).
  usePrefs((p) => p.lang);
  const themeChoice = usePrefs((p) => p.theme);
  // A history case's deformed shape played (Display > Deformed, Animate): one player for every view.
  useHistoryPlayback();

  useEffect(() => {
    backend.setTheme(themeChoice === "system" ? null : themeChoice);
  }, [themeChoice]);

  useEffect(() => {
    backend.setTitle(`${dirty ? "* " : ""}${fileName} - OSAB`);
  }, [fileName, dirty]);

  useEffect(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("pointerdown", onPointerDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("pointerdown", onPointerDown, true);
    };
  }, []);

  return (
    <div className="app">
      <MenuBar />
      <Toolbar />
      <div className="main">
        <SidePanel />
        <Views />
        {memberPanel && <MemberDiagram />}
      </div>
      <StatusBar />
      <Notice />
      <Dialogs />
    </div>
  );
}
