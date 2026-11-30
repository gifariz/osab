import { useState } from "react";

import { ViewList } from "./ViewList";
import { useShallow } from "zustand/react/shallow";

import { useStore } from "../state/store";
import { usePrefs } from "../state/prefs";
import { t, type Key } from "../i18n";
import { cmdLabel, commands, type CommandName } from "./commands";
import { ToolIcon } from "./toolbarIcons";

export interface ToolGroup {
  id: string;
  label: Key;
  buttons: { name: CommandName; text: Key; title?: Key }[];
}

export const TOOL_GROUPS: ToolGroup[] = [
  {
    id: "file",
    label: "tbg.file",
    buttons: [
      { name: "newModel", text: "tb.new" },
      { name: "open", text: "tb.open" },
      { name: "save", text: "tb.save" },
    ],
  },
  {
    id: "undo",
    label: "tbg.undo",
    buttons: [
      { name: "undo", text: "tb.undo", title: "tb.undoTitle" },
      { name: "redo", text: "tb.redo", title: "tb.redoTitle" },
    ],
  },
  {
    id: "draw",
    label: "tbg.draw",
    buttons: [
      { name: "select", text: "tb.select" },
      { name: "drawJoint", text: "tb.joint" },
      { name: "drawFrame", text: "tb.frame" },
      { name: "drawArea", text: "tb.area", title: "tb.areaTitle" },
      { name: "drawLink", text: "tb.link", title: "tb.linkTitle" },
    ],
  },
  {
    id: "view",
    label: "tbg.view",
    buttons: [
      { name: "view3d", text: "tb.3d" },
      { name: "parallel", text: "tb.parallel", title: "tb.parallelTitle" },
      { name: "viewPlan", text: "tb.plan" },
      { name: "viewElev", text: "tb.elev", title: "tb.elevTitle" },
      { name: "viewDown", text: "tb.down", title: "tb.downTitle" },
      { name: "viewUp", text: "tb.up", title: "tb.upTitle" },
      { name: "fit", text: "tb.fit", title: "tb.fitTitle" },
      { name: "measure", text: "tb.measure", title: "tb.measureTitle" },
      { name: "extrude", text: "tb.extrude", title: "tb.extrudeTitle" },
      { name: "displayOptions", text: "tb.display", title: "tb.displayTitle" },
    ],
  },
  {
    id: "visibility",
    label: "tbg.visibility",
    buttons: [
      { name: "hideSelection", text: "tb.hide", title: "tb.hideTitle" },
      { name: "showOnlySelection", text: "tb.showOnly", title: "tb.showOnlyTitle" },
      { name: "showAll", text: "tb.showAll", title: "tb.showAllTitle" },
    ],
  },
  { id: "run", label: "tbg.run", buttons: [{ name: "run", text: "tb.run" }] },
  {
    id: "results",
    label: "tbg.results",
    buttons: [
      { name: "showModel", text: "tb.model", title: "tb.modelTitle" },
      { name: "showDeformed", text: "tb.deformed" },
      { name: "showForces", text: "tb.forces" },
      { name: "showShellForces", text: "tb.shellForces" },
      { name: "showReactions", text: "tb.reactions" },
      { name: "tables", text: "tb.tables" },
    ],
  },
];

/** A button's text without the symbol some texts start with (the icon shows it now). */
const plainText = (s: string) => s.replace(/^[^\p{L}\p{N}]+\s*/u, "");

export function Toolbar() {
  useStore(useShallow((s) => [s.selection, s.results, s.past.length, s.future.length, s.tool, s.view, s.display, s.running, s.hidden, s.leftTab]));
  const running = useStore((s) => s.running);
  const { toolbarTexts, toolbarHidden, toolbarShrunk, set } = usePrefs();
  const [list, setList] = useState<{ which: "plan" | "elevation"; anchor: DOMRect } | null>(null);
  return (
    <div className="toolbar">
      {list && <ViewList which={list.which} anchor={list.anchor} onClose={() => setList(null)} />}
      {TOOL_GROUPS.filter((g) => !toolbarHidden.includes(g.id)).map((g) => {
        const shrunk = toolbarShrunk.includes(g.id);
        const checkedOf = (name: CommandName) => {
          const c = commands[name];
          return "checked" in c && c.checked ? c.checked() : false;
        };
        // Shrunk: only the active button (else the first) and the button that expands the group.
        const shown = shrunk ? [g.buttons.find((b) => checkedOf(b.name)) ?? g.buttons[0]] : g.buttons;
        return (
          <div key={g.id} className="tool-group" data-group={g.id}>
            {shown.map((b) => {
              const c = commands[b.name];
              const enabled = "enabled" in c && c.enabled ? c.enabled() : true;
              const full = b.name === "run" && running ? t("tb.running") : t(b.text);
              const text = plainText(full);
              return (
                <span key={b.name} className="tool-with-list">
                  <button
                    className={checkedOf(b.name) ? "tool active" : "tool"}
                    disabled={!enabled}
                    aria-label={full}
                    title={b.title ? t(b.title) : `${cmdLabel(b.name)}${"shortcut" in c && c.shortcut ? ` (${c.shortcut})` : ""}`}
                    onClick={() => c.run()}
                  >
                    <ToolIcon name={b.name} />
                    {toolbarTexts && text && <span className="tool-text">{text}</span>}
                  </button>
                  {(b.name === "viewPlan" || b.name === "viewElev") && (
                    <button
                      className="tool tool-drop"
                      aria-label={t(b.name === "viewPlan" ? "vl.openPlans" : "vl.openElevations")}
                      title={t(b.name === "viewPlan" ? "vl.openPlans" : "vl.openElevations")}
                      aria-haspopup="menu"
                      onClick={(e) => {
                        const r = (e.currentTarget.parentElement as HTMLElement).getBoundingClientRect();
                        setList(list ? null : { which: b.name === "viewPlan" ? "plan" : "elevation", anchor: r });
                      }}
                    >
                      ▾
                    </button>
                  )}
                </span>
              );
            })}
            {g.buttons.length > 1 && (
              <button
                className="tool tool-shrink"
                aria-label={t(shrunk ? "tb.expandGroup" : "tb.shrinkGroup", { group: t(g.label) })}
                title={t(shrunk ? "tb.expandGroup" : "tb.shrinkGroup", { group: t(g.label) })}
                onClick={() => set({ toolbarShrunk: shrunk ? toolbarShrunk.filter((x) => x !== g.id) : [...toolbarShrunk, g.id] })}
              >
                {shrunk ? "›" : "‹"}
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
