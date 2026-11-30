// The view's right-click menu (a right click without drag on empty space, or while drawing): finish or cancel
// what is being drawn, stories and grid, what is shown, display options and preferences.

import { t } from "../i18n";
import { cmdLabel, commands, type CommandName } from "./commands";
import type { MenuItem } from "./ContextMenu";
import { cancelDrawing, finishDrawing } from "./ViewportPanel";

/** A menu command as a right-click menu item (enabled and ticked as in the menu bar). */
function item(name: CommandName): MenuItem {
  const c = commands[name];
  return {
    label: cmdLabel(name),
    run: c.run,
    enabled: !("enabled" in c) || !c.enabled || c.enabled(),
    checked: "checked" in c && c.checked ? c.checked() : undefined,
  };
}

/** The items of the view's right-click menu; `drawing`: a chain, an area or a measure is being drawn. */
export function viewMenuItems(drawing: boolean): (MenuItem | "-")[] {
  return [
    ...(drawing ? ([{ label: t("ctx.finish"), run: finishDrawing }, { label: t("ctx.cancel"), run: cancelDrawing }, "-"] as (MenuItem | "-")[]) : []),
    item("storyData"),
    item("editGrid"),
    item("showGrid"),
    "-",
    item("showOnlySelection"),
    item("hideSelection"),
    item("invertVisibility"),
    item("restoreVisibility"),
    item("showAll"),
    "-",
    item("snapOptions"),
    item("displayOptions"),
    item("preferences"),
  ];
}
