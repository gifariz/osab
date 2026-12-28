// A run the solver refuses leaves its message in the Results pane's Messages (the notice goes after a few seconds);
// Check Model shows a model the solver refuses as an error (no run offered); the memory question's figures agree with
// what the solver compares.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { messageText } from "./i18n";

const analyze = vi.fn();
const confirm = vi.fn();
vi.mock("./ipc/backend", async (importOriginal) => {
  const real = await importOriginal<typeof import("./ipc/backend")>();
  return { ...real, backend: { ...real.backend, analyze, confirm } };
});

const { runAnalysis } = await import("./actions");
const { BackendError } = await import("./ipc/backend");
const { useStore } = await import("./state/store");
const { exampleModel, EXAMPLES } = await import("./examples/examples");
const { gbTexts, refusedIssue, usableGb } = await import("./model/runChecks");

describe("a refused run", () => {
  beforeEach(() => {
    analyze.mockReset();
    confirm.mockReset();
    useStore.getState().load(exampleModel(EXAMPLES[0]), "example.osab", null);
    useStore.getState().setLeftTab("model");
  });

  it("keeps the solver's message in Messages and shows the Results pane", async () => {
    analyze.mockRejectedValueOnce(new BackendError({ kind: "invalid", message: "invalid model: frame C1: section S9 not found" }));
    await runAnalysis(true);
    const s = useStore.getState();
    expect(s.results).toBeNull();
    expect(s.messages).toEqual(["The analysis did not run: invalid model: frame C1: section S9 not found"]);
    expect(s.leftTab).toBe("results");
    expect(s.running).toBe(false);
  });

  it("above the browser version's limit: the message stays, with the button for the Windows app; other refusals have none", async () => {
    analyze.mockRejectedValueOnce(new BackendError({ kind: "too_big", message: "too big", joints: 9261, limit: 8000 }));
    await runAnalysis(true);
    expect(useStore.getState().notice).toEqual({ text: "too big", level: "error", download: true });
    analyze.mockRejectedValueOnce(new BackendError({ kind: "invalid", message: "invalid model" }));
    await runAnalysis(true);
    expect(useStore.getState().notice).toEqual({ text: "invalid model", level: "error" });
  });

  it("a run the user stopped leaves no such message", async () => {
    analyze.mockRejectedValueOnce(new BackendError({ kind: "stopped", message: "Stopped." }));
    await runAnalysis(true);
    expect(useStore.getState().messages).toEqual([]);
  });

  it("asks about memory with the part of the free memory a run may use, so the figures do not contradict", async () => {
    // Needs 8.84 GB with 8.84 GB free (a run may use 7.84 GB of it).
    analyze.mockRejectedValueOnce(new BackendError({ kind: "too_big_for_memory", message: "solver text", needed_gb: 8.84, free_gb: 8.84 }));
    confirm.mockResolvedValueOnce(false);
    await runAnalysis(true);
    const ask = confirm.mock.calls[0][0] as string;
    expect(ask).toContain("needs about 8.8 GB");
    expect(ask).toContain("Of the 8.8 GB free when it was measured, a run may use 7.8 GB");
    // Declined: the message stays in Messages.
    expect(useStore.getState().messages[0]).toContain("needs about 8.8 GB");
  });
});

describe("the run's checks", () => {
  it("what a run may use of the free memory: all but a tenth, at least 1 GB left", () => {
    expect(usableGb(20)).toBeCloseTo(18);
    expect(usableGb(8)).toBeCloseTo(7);
    expect(usableGb(0.5)).toBe(0);
    // Amounts that differ never read as equal.
    expect(gbTexts(7.93, 7.91)).toEqual(["7.93", "7.91"]);
    expect(gbTexts(8.84, 7.84)).toEqual(["8.8", "7.8"]);
  });

  it("an estimate the solver refuses is an error in Check Model; other failures are not", () => {
    const issue = refusedIssue({ kind: "invalid", message: "invalid model: x" })!;
    expect({ ...issue, message: messageText(issue.message) }).toEqual({ level: "error", message: "The analysis refuses this model: invalid model: x" });
    expect(refusedIssue({ kind: "json", message: "bad json" })?.level).toBe("error");
    expect(refusedIssue({ kind: "io", message: "disk" })).toBeNull();
  });
});
