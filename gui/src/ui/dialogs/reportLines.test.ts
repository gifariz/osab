// The converter's report in the app in words: no rule keys, field paths or task names (the walk-through, 2026-11-29).
import { describe, expect, it } from "vitest";
import { ignoredLine, notWrittenLine } from "./ConvertDialogs";

describe("report lines", () => {
  it("lists an ignored item by its reason, not its rule key", () => {
    const line = ignoredLine({ rule: "controls.rllf", reason: "live load reduction: OSAB does not reduce live loads", count: 1 });
    expect(line).toBe("live load reduction: OSAB does not reduce live loads (1×)");
    expect(line).not.toContain("controls.rllf");
  });
  it("lists a not-written item in the converter's words when it gives them", () => {
    expect(notWrittenLine({ what: "materials[].fr", words: "materials: modulus of rupture", reason: "the text model has no such data", count: 2 })).toBe(
      "materials: modulus of rupture (2×) - the text model has no such data",
    );
    expect(notWrittenLine({ what: "frames (on sections not written)", reason: "not written yet", count: 3 })).toBe("frames (on sections not written) (3×) - not written yet");
  });
});
