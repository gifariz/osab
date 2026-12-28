import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";

import { t } from "../i18n";
import type { Id } from "../model/types";
import { useStore, type DialogName } from "../state/store";

/** Open windows, the one used last at the end: Esc closes only that one (or a window opened from inside it). */
const open: object[] = [];

/** The window a dialog is shown in (several can be open): its name, the item it was opened on, its place in the stack. */
export const WindowContext = createContext<{ name: DialogName; item: Id | null; z: number } | null>(null);

/** The item this window was opened on (Define windows: the definition to show first). */
export const useWindowItem = () => useContext(WindowContext)?.item ?? null;

/** Where each window was moved to (this session), by its name. */
const places = new Map<string, { x: number; y: number }>();

// Help texts: the explanations in windows and in the side panel (`p.hint` without `note`) show only while help is
// on. One switch for all of them, kept between sessions; `note` texts (status, values, warnings) always show.
const HELP_KEY = "osab.help";
const helpListeners = new Set<() => void>();
let helpOn = (() => {
  try {
    return localStorage.getItem(HELP_KEY) === "1";
  } catch {
    return false;
  }
})();
const showHelp = (on: boolean) => {
  helpOn = on;
  document.body.classList.toggle("show-help", on);
  try {
    localStorage.setItem(HELP_KEY, on ? "1" : "0");
  } catch {
    // Not kept: the switch still works for this session.
  }
  helpListeners.forEach((l) => l());
};
if (typeof document !== "undefined") document.body.classList.toggle("show-help", helpOn);
const subscribeHelp = (l: () => void) => {
  helpListeners.add(l);
  return () => void helpListeners.delete(l);
};

/** The ? that shows or hides the explanations (in every window title bar that has some, and in the side panel). */
export function HelpButton() {
  const help = useSyncExternalStore(subscribeHelp, () => helpOn);
  return (
    <button className={help ? "dialog-help on" : "dialog-help"} onClick={() => showHelp(!help)} aria-label={t("dlg.help")} aria-pressed={help} title={t(help ? "dlg.helpHide" : "dlg.helpShow")}>
      ?
    </button>
  );
}

/**
 * A window with a title, content and buttons; Esc or the × closes it. Windows opened from the menus are not modal:
 * several can be open while the view is used; each is moved by its title bar and resized by its corner, and the one
 * clicked comes to the front. A window opened from inside another (with `onClose`) is modal on top of it. While
 * points are picked in the view for it, it is hidden (its fields keep their values) and Esc ends the picking.
 */
export function Dialog(props: { title: string; children: ReactNode; buttons?: ReactNode; wide?: boolean; onClose?: () => void; beforeClose?: () => boolean | Promise<boolean> }) {
  const win = useContext(WindowContext);
  const floating = !!win && !props.onClose;
  const doClose = props.onClose ?? (() => (win ? useStore.getState().closeDialog(win.name) : useStore.getState().openDialog(null)));
  const close = () => {
    if (!props.beforeClose) {
      doClose();
      return;
    }
    void Promise.resolve(props.beforeClose()).then((ok) => {
      if (ok) doClose();
    });
  };
  const picking = useStore((s) => s.pick !== null);
  // Shown inactive (a dimmed title bar) unless it is the front window and the windows are active.
  const active = useStore((s) => !floating || (s.windowActive && s.dialog === win?.name));
  const self = useRef({});
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ x: number; y: number } | null>(() => (floating && win ? (places.get(win.name) ?? null) : null));
  // The ? button shows only on windows that have explanations (looked up after each render).
  const [hasHelp, setHasHelp] = useState(false);
  useLayoutEffect(() => {
    const found = !!box.current?.querySelector(".dialog-body p.hint:not(.note)");
    if (found !== hasHelp) setHasHelp(found);
  });
  useEffect(() => {
    const me = self.current;
    open.push(me);
    return () => void open.splice(open.indexOf(me), 1);
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // The front window's Esc, while it is active (or points are being picked for it, or it is modal on another).
      const s = useStore.getState();
      if (e.key === "Escape" && open[open.length - 1] === self.current && (!floating || s.windowActive || s.pick)) {
        e.stopPropagation();
        if (useStore.getState().pick) useStore.getState().cancelPick();
        else close();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [close, floating]);
  /** This window to the front (and the last Esc closes). */
  const toFront = () => {
    const me = self.current;
    if (open[open.length - 1] !== me) {
      open.splice(open.indexOf(me), 1);
      open.push(me);
    }
    const s = useStore.getState();
    if (win && (s.dialog !== win.name || !s.windowActive)) s.focusDialog(win.name);
  };
  /** Dragging the title bar moves the window (kept on screen). */
  const onTitleDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!floating || e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    const el = box.current;
    if (!el) return;
    e.preventDefault();
    const r = el.getBoundingClientRect();
    const dx = e.clientX - r.left;
    const dy = e.clientY - r.top;
    const title = e.currentTarget;
    title.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const x = Math.min(Math.max(ev.clientX - dx, 40 - r.width), window.innerWidth - 40);
      const y = Math.min(Math.max(ev.clientY - dy, 0), window.innerHeight - 30);
      setPlace({ x, y });
    };
    const up = (ev: PointerEvent) => {
      move(ev);
      if (win) places.set(win.name, { x: Math.min(Math.max(ev.clientX - dx, 40 - r.width), window.innerWidth - 40), y: Math.min(Math.max(ev.clientY - dy, 0), window.innerHeight - 30) });
      title.removeEventListener("pointermove", move);
      title.removeEventListener("pointerup", up);
      title.removeEventListener("pointercancel", up);
    };
    title.addEventListener("pointermove", move);
    title.addEventListener("pointerup", up);
    title.addEventListener("pointercancel", up);
  };
  const frame = (
    <div
      ref={box}
      className={`${props.wide ? "dialog wide" : "dialog"}${floating ? " floating" : ""}${active ? "" : " inactive"}`}
      role="dialog"
      aria-label={props.title}
      onPointerDownCapture={floating ? toFront : undefined}
      style={
        floating
          ? {
              zIndex: 40 + (win?.z ?? 0),
              // A moved window ends above the bottom of the screen (its body then scrolls, the buttons stay in sight).
              ...(place ? { left: place.x, top: place.y, maxHeight: `calc(100vh - ${Math.max(place.y, 0) + 8}px)` } : // A new window: in the middle, each further one a little lower and to the right of the others.
                  { left: `calc(50% + ${28 * (win?.z ?? 0)}px)`, top: `calc(50% + ${28 * (win?.z ?? 0)}px)`, transform: "translate(-50%, -50%)", maxHeight: `calc(88vh - ${56 * (win?.z ?? 0)}px)` }),
              ...(picking ? { display: "none" } : {}),
            }
          : undefined
      }
    >
      <div className="dialog-title" onPointerDown={onTitleDown}>
        <span>{props.title}</span>
        <span className="dialog-title-buttons">
          {hasHelp && <HelpButton />}
          <button className="dialog-x" onClick={close} aria-label={t("dlg.closeWindow")} title={t("dlg.closeTitle")}>
            ×
          </button>
        </span>
      </div>
      <div className="dialog-body">{props.children}</div>
      {props.buttons && <div className="dialog-buttons">{props.buttons}</div>}
    </div>
  );
  if (floating) return frame;
  return (
    <div className="dialog-backdrop" style={picking ? { display: "none" } : undefined} onMouseDown={(e) => e.target === e.currentTarget && close()}>
      {frame}
    </div>
  );
}

/** A labelled number input that keeps the text while typing. */
export function NumberField(props: { label: string; value: string; onChange(v: string): void; unit?: string; width?: number; name?: string; disabled?: boolean; title?: string; placeholder?: string }) {
  return (
    <label className="field" title={props.title}>
      <span className="field-label">{props.label}</span>
      <input
        name={props.name ?? props.label}
        aria-label={props.label}
        value={props.value}
        disabled={props.disabled}
        placeholder={props.placeholder}
        style={props.width ? { width: props.width } : undefined}
        onChange={(e) => props.onChange(e.target.value)}
      />
      {props.unit && <span className="field-unit">{props.unit}</span>}
    </label>
  );
}

/** Reads a number typed by the user (blank counts as 0 when `blankZero`). */
export function parseNumber(text: string, blankZero = false): number | null {
  const t = text.trim();
  if (t === "") return blankZero ? 0 : null;
  const v = Number(t);
  return Number.isFinite(v) ? v : null;
}
