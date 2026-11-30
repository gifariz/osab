import { describe, expect, it } from "vitest";

import { commands, keyName, shortcuts } from "./commands";

/** The key event a shortcut text such as "Ctrl+Shift+F3" or "Ctrl+W" stands for. */
function event(text: string) {
  const parts = text.split("+");
  const key = parts[parts.length - 1];
  const ctrl = parts.includes("Ctrl");
  const shift = parts.includes("Shift");
  // A letter: lower case, upper case with Shift (as the browser reports it).
  const k = key.length === 1 ? (shift ? key.toUpperCase() : key.toLowerCase()) : key === "Del" ? "Delete" : key === "PgUp" ? "PageUp" : key === "PgDn" ? "PageDown" : key === "Esc" ? "Escape" : key;
  return { ctrlKey: ctrl, metaKey: false, shiftKey: shift, key: k };
}

describe("keyboard shortcuts", () => {
  it("every shortcut shown in the menus runs its command", () => {
    for (const [name, c] of Object.entries(commands)) {
      const text = "shortcut" in c ? c.shortcut : undefined;
      if (!text || text === "Esc") continue;
      expect(shortcuts[keyName(event(text))], `${name} (${text})`).toBe(name);
    }
  });

  it("views, zoom and visibility keys as in the usual building programs", () => {
    expect(shortcuts["Ctrl+Shift+F1"]).toBe("viewPlan");
    expect(shortcuts["Ctrl+Shift+F2"]).toBe("viewXZ");
    expect(shortcuts["Ctrl+Shift+F3"]).toBe("view3d");
    expect(shortcuts.F3).toBe("fit");
    expect(shortcuts[keyName({ ctrlKey: false, metaKey: false, shiftKey: true, key: "F2" })]).toBe("zoomIn");
    expect(shortcuts["Ctrl+Shift+J"]).toBe("showOnlySelection");
    expect(shortcuts["Ctrl+Shift+A"]).toBe("showAll");
    // Shift with a character key alone is the character (typing), not a shortcut.
    expect(keyName({ ctrlKey: false, metaKey: false, shiftKey: true, key: "A" })).toBe("A");
  });
});
