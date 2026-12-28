import { describe, expect, it } from "vitest";

import { RUN_LOG_MAX_LINES } from "../state/slices/results";
import { useStore } from "../state/store";

describe("runLog bounded buffer", () => {
  it("caps stored lines at RUN_LOG_MAX_LINES and stays fast for 100,000+ progress lines", () => {
    const N = 100_000;
    const sample = Array.from(
      { length: N },
      (_, i) =>
        `EQ1: t ${(i * 0.001).toFixed(6).padStart(11)} s, h 1.000e-3 s, accepted iterations 0 +  2, evaluations   3 (Newton 2, kink 1, halved 0), factorizations 1, halvings 0, unbalance 1.234e-7`,
    );

    const store = useStore.getState();
    store.setRunLog([]);

    const t0 = performance.now();
    // Simulate streaming in realistic batches (e.g. 250 lines per frame flush).
    const batch = 250;
    for (let i = 0; i < N; i += batch) {
      store.addRunLogLines(sample.slice(i, i + batch));
    }
    const text = useStore.getState().runLog.join("\n");
    const elapsedMs = performance.now() - t0;

    const after = useStore.getState();
    expect(after.runLog.length).toBe(RUN_LOG_MAX_LINES);
    expect(after.runLogDropped).toBe(N - RUN_LOG_MAX_LINES);
    expect(after.runLog[0]).toBe(sample[N - RUN_LOG_MAX_LINES]);
    expect(after.runLog[after.runLog.length - 1]).toBe(sample[N - 1]);
    expect(text.length).toBeGreaterThan(0);
    // Bounded ingestion + text join for 100,000 lines should stay well under 2 seconds.
    expect(elapsedMs).toBeLessThan(2000);
    // Clean up store state for subsequent tests.
    store.setRunLog([]);
    expect(useStore.getState().runLogDropped).toBe(0);
  });

  it("bounds setRunLog directly when given more than RUN_LOG_MAX_LINES lines", () => {
    const N = RUN_LOG_MAX_LINES + 500;
    const lines = Array.from({ length: N }, (_, i) => `line ${i}`);
    useStore.getState().setRunLog(lines);
    const s = useStore.getState();
    expect(s.runLog.length).toBe(RUN_LOG_MAX_LINES);
    expect(s.runLogDropped).toBe(500);
    expect(s.runLog[0]).toBe("line 500");
    expect(s.runLog[s.runLog.length - 1]).toBe(`line ${N - 1}`);
    useStore.getState().setRunLog([]);
  });
});
