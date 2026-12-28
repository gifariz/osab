import { beforeEach, describe, expect, it, vi } from "vitest";

const analyze = vi.fn();
vi.mock("../ipc/backend", async (importOriginal) => {
  const real = await importOriginal<typeof import("../ipc/backend")>();
  return { ...real, backend: { ...real.backend, analyze } };
});

const { runAnalysis } = await import("../actions");
const { BackendError } = await import("../ipc/backend");
const { useStore } = await import("../state/store");
const { DEFAULT_PREFS, usePrefs } = await import("../state/prefs");
const { exampleModel, EXAMPLES } = await import("../examples/examples");

describe("Stop and resume run options", () => {
  beforeEach(() => {
    analyze.mockReset();
    usePrefs.getState().set({ restartEveryMin: DEFAULT_PREFS.restartEveryMin });
    useStore.getState().load(exampleModel(EXAMPLES[0]), "example.osab", null);
  });

  it("defaults restartEveryMin to null (off) and passes resume: true on normal Run", async () => {
    expect(usePrefs.getState().restartEveryMin).toBeNull();
    analyze.mockRejectedValueOnce(new BackendError({ kind: "stopped", message: "Analysis stopped." }));
    await runAnalysis(true);
    expect(analyze).toHaveBeenCalledTimes(1);
    const opts = analyze.mock.calls[0][4];
    expect(opts).toEqual({ resume: true, restartEveryMinutes: null });
  });

  it("passes resume: false when Run from Start is chosen and forwards restartEveryMin", async () => {
    usePrefs.getState().set({ restartEveryMin: 5 });
    analyze.mockRejectedValueOnce(new BackendError({ kind: "stopped", message: "Analysis stopped." }));
    await runAnalysis(true, false, true);
    const opts = analyze.mock.calls[0][4];
    expect(opts).toEqual({ resume: false, restartEveryMinutes: 5 });
  });

  it("reports the last run log lines when a run is stopped", async () => {
    analyze.mockImplementationOnce(async (_m, _f, _p, onLog) => {
      onLog?.(["case NL_TH: t = 0.010 s", "NL_TH: t = 0.020 s, 3 iterations, unbalance 1.2e-6"]);
      throw new BackendError({ kind: "stopped", message: "Analysis stopped." });
    });
    await runAnalysis(true);
    const s = useStore.getState();
    expect(s.notice?.text).toContain("Analysis stopped");
    expect(s.notice?.text).toContain("NL_TH: t = 0.020 s");
    expect(s.messages[0]).toContain("NL_TH: t = 0.020 s");
  });
});
