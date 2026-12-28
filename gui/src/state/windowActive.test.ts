import { beforeEach, describe, expect, it } from "vitest";

import { startModel, useStore } from "./store";

const get = useStore.getState;

describe("the active window", () => {
  beforeEach(() => {
    get().load(startModel(), "Untitled.osab", null);
    for (const w of [...get().windows]) get().closeDialog(w.name);
  });

  it("is the window opened or clicked last; a click outside makes the windows inactive", () => {
    expect(get().windowActive).toBe(false);
    get().openDialog("materials");
    get().openDialog("sections");
    expect([get().dialog, get().windowActive]).toEqual(["sections", true]);
    get().deactivateWindows();
    expect([get().dialog, get().windowActive]).toEqual(["sections", false]);
    expect(get().windows.map((w) => w.name)).toEqual(["materials", "sections"]);
    get().focusDialog("materials");
    expect([get().dialog, get().windowActive]).toEqual(["materials", true]);
  });

  it("passes to the window behind when the active one closes, not when an inactive one does", () => {
    get().openDialog("materials");
    get().openDialog("sections");
    get().closeDialog("sections");
    expect([get().dialog, get().windowActive]).toEqual(["materials", true]);
    get().openDialog("sections");
    get().deactivateWindows();
    get().closeDialog("sections");
    expect([get().dialog, get().windowActive]).toEqual(["materials", false]);
    get().closeDialog("materials");
    expect([get().dialog, get().windowActive]).toEqual([null, false]);
  });
});
