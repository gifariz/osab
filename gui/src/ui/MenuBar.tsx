import { useEffect, useRef, useState } from "react";

import { useShallow } from "zustand/react/shallow";

import { useStore } from "../state/store";
import { t, type Key } from "../i18n";
import { DownloadButton } from "./DownloadButton";
import { cmdLabel, commands, menus, type Command, type CommandName, type MenuEntry } from "./commands";

export function MenuBar() {
  const [open, setOpen] = useState<string | null>(null);
  // The submenu shown, at its item's right edge (page coordinates).
  const [sub, setSub] = useState<{ key: Key; x: number; y: number } | null>(null);
  const openMenu = (title: string | null) => {
    setOpen(title);
    setSub(null);
  };
  /** A command's item: runs it and closes the menu. */
  const item = (name: CommandName, onEnter?: () => void) => {
    const c: Command = commands[name];
    const enabled = c.enabled ? c.enabled() : true;
    return (
      <button
        key={name}
        role="menuitem"
        className="menu-item"
        disabled={!enabled}
        onMouseEnter={onEnter}
        onClick={() => {
          openMenu(null);
          c.run();
        }}
      >
        <span className="check">{c.checked?.() ? "✓" : ""}</span>
        <span className="label">{cmdLabel(name)}</span>
        <span className="shortcut">{c.shortcut ?? ""}</span>
      </button>
    );
  };
  const bar = useRef<HTMLDivElement>(null);
  // Re-render when state that enables or checks items changes.
  useStore(useShallow((s) => [s.selection, s.results, s.past.length, s.future.length, s.tool, s.view, s.display, s.running, s.hidden, s.leftTab]));

  useEffect(() => {
    const close = (e: MouseEvent) => {
      if (!bar.current?.contains(e.target as Node)) openMenu(null);
    };
    // Esc closes an open menu (and its submenu).
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") openMenu(null);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", key);
    };
  }, []);

  return (
    <div className="menubar" ref={bar} role="menubar">
      {menus.map((m) => (
        <div key={m.title} className="menu">
          <button
            className={open === m.title ? "menu-title open" : "menu-title"}
            onClick={() => openMenu(open === m.title ? null : m.title)}
            onMouseEnter={() => open && open !== m.title && openMenu(m.title)}
          >
            {t(m.title)}
          </button>
          {open === m.title && (
            <div className="menu-items" role="menu">
              {m.items.map((entry, i) => {
                if (entry === "-") return <div key={i} className="menu-sep" />;
                if (typeof entry === "object") {
                  const shown = sub?.key === entry.sub;
                  // A submenu opens beside its item (on hover or click), outside the menu's scrolling list.
                  const show = (e: React.MouseEvent<HTMLButtonElement>) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    // Inside the window: on the item's left when there is no room on its right, moved up to fit
                    // (a list taller than the window scrolls).
                    const width = 270;
                    const height = 12 + 30 * entry.items.length;
                    const right = r.right + width <= window.innerWidth;
                    const x = right ? r.right : Math.max(0, r.left - width);
                    // On a phone neither side has room: under its item, which stays in sight.
                    const under = !right && r.left < width;
                    const y = under ? r.bottom : Math.max(4, Math.min(r.top - 5, window.innerHeight - 8 - height));
                    setSub({ key: entry.sub, x, y });
                  };
                  return (
                    <button
                      key={entry.sub}
                      role="menuitem"
                      aria-haspopup="menu"
                      aria-expanded={shown}
                      className={shown ? "menu-item submenu-item open" : "menu-item submenu-item"}
                      onMouseEnter={show}
                      onClick={show}
                    >
                      <span className="check" />
                      <span className="label">{t(entry.sub)}</span>
                      <span className="shortcut" aria-hidden="true">
                        ▸
                      </span>
                    </button>
                  );
                }
                return item(entry, () => setSub(null));
              })}
            </div>
          )}
          {open === m.title && sub && (
            <div className="menu-items submenu" role="menu" aria-label={t(sub.key)} style={{ left: sub.x, top: sub.y, maxHeight: window.innerHeight - sub.y - 8 }}>
              {(m.items.find((e): e is Exclude<MenuEntry, string> => typeof e === "object" && e.sub === sub.key)?.items ?? []).map((name, i) =>
                name === "-" ? <div key={i} className="menu-sep" /> : item(name),
              )}
            </div>
          )}
        </div>
      ))}
      <DownloadButton className="download-button" />
    </div>
  );
}
