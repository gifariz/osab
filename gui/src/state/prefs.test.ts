import { describe, expect, it } from "vitest";

import { DEFAULT_PREFS, PREFS_VERSION, readTheme } from "./prefs";

describe("the saved theme", () => {
  it("is light by default, and an old saved Same as Windows (the default then) reads as light", () => {
    expect(DEFAULT_PREFS.theme).toBe("light");
    expect(readTheme({})).toBe("light");
    expect(readTheme({ theme: "system" })).toBe("light");
    expect(readTheme({ theme: "system", v: 1 })).toBe("light");
    expect(readTheme({ theme: "nonsense", v: PREFS_VERSION })).toBe("light");
  });

  it("keeps dark, and Same as Windows saved since this version", () => {
    expect(readTheme({ theme: "dark" })).toBe("dark");
    expect(readTheme({ theme: "system", v: PREFS_VERSION })).toBe("system");
    expect(readTheme({ theme: "light", v: PREFS_VERSION })).toBe("light");
  });
});
