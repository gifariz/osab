import { describe, expect, it } from "vitest";

import { useStore } from "../state/store";
import { errorText, safely } from "./ErrorGuard";

describe("drawing errors", () => {
  it("a step that throws gives its fallback and says so once in the status line", async () => {
    const fail = () => {
      throw new TypeError("x is undefined");
    };
    expect(safely("results", fail, () => "empty")).toBe("empty");
    expect(safely("results", fail, () => "empty")).toBe("empty");
    await Promise.resolve();
    const notice = useStore.getState().notice;
    expect(notice?.level).toBe("error");
    // It stays until clicked, so it can be read and copied.
    expect(notice?.sticky).toBe(true);
    expect(notice?.text).toContain("results could not be drawn: TypeError: x is undefined");
  });

  it("a step that works is left alone", () => {
    expect(safely("model", () => 42, () => 0)).toBe(42);
  });

  it("names the error and where it came from", () => {
    expect(errorText(new RangeError("too big"))).toMatch(/^RangeError: too big/);
    expect(errorText("plain")).toBe("plain");
  });
});
