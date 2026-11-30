import { describe, expect, it } from "vitest";

import { TOOL_GROUPS } from "./Toolbar";
import { hasIcon } from "./toolbarIcons";

describe("toolbar", () => {
  it("every toolbar button has an icon, and the groups have unique ids", () => {
    const missing = TOOL_GROUPS.flatMap((g) => g.buttons.map((b) => b.name)).filter((n) => !hasIcon(n));
    expect(missing).toEqual([]);
    expect(new Set(TOOL_GROUPS.map((g) => g.id)).size).toBe(TOOL_GROUPS.length);
  });
});
