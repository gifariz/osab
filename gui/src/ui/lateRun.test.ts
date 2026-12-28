// A run that ends after another model came on screen (actions.ts): that model keeps its own results and messages.

import { beforeEach, expect, it, vi } from "vitest";

import { en } from "../i18n/en";
import { addFrame, addNode, newModel, setRestraints } from "../model/ops";
import type { Results } from "../model/types";
import { useStore } from "../state/store";

const analyze = vi.fn();
const confirm = vi.fn();
vi.mock("../ipc/backend", async (original) => {
  const real = await original<typeof import("../ipc/backend")>();
  return { ...real, backend: { ...real.backend, analyze: (...a: unknown[]) => analyze(...a), confirm: (...a: unknown[]) => confirm(...a) } };
});

const { runAnalysis } = await import("../actions");
const { BackendError } = await import("../ipc/backend");

const get = useStore.getState;
const resultsOf = (title: string) => ({ title, units: { force: "kN", length: "m" }, notes: [], cases: [{ id: "DEAD" }] }) as unknown as Results;

beforeEach(() => {
  analyze.mockReset();
  confirm.mockReset();
  let m = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
  for (const z of [0, 4]) m = addNode(m, [0, 0, z]).model;
  const [a, b] = m.nodes.map((n) => n.id);
  m = addFrame(m, a, b, { section: m.sections[0].id, material: m.materials[0].id } as Parameters<typeof addFrame>[3]).model;
  m = setRestraints(m, [a], [true, true, true, true, true, true] as never);
  get().load(m, "first.osab", null);
});

it("another model opened meanwhile keeps its own results", async () => {
  let end!: (r: Results) => void;
  analyze.mockReturnValueOnce(new Promise<Results>((r) => (end = r)));
  const done = runAnalysis(true);
  get().load(structuredClone(get().model), "other.osab", null);
  get().setResults(resultsOf("other"));
  end(resultsOf("new"));
  await done;
  expect(get().results?.title).toBe("other");
  expect(get().notice?.text).toBe(en["msg.runLeft"].replace("{name}", "first.osab"));
});

it("nor does a run that fails, is stopped or asks for more memory take them, and nothing is run of the other model", async () => {
  for (const [kind, key] of [["unstable", "msg.runLeftFailed"], ["stopped", "msg.runLeftFailed"], ["too_big_for_memory", "msg.runLeftFailed"], ["left", "msg.runLeft"], ["left_saved", "msg.runLeftSaved"]] as const) {
    let fail!: (e: Error) => void;
    analyze.mockReset();
    analyze.mockReturnValueOnce(new Promise<Results>((_, r) => (fail = r)));
    get().load(structuredClone(get().model), "first.osab", null);
    const done = runAnalysis(true);
    get().load(structuredClone(get().model), "other.osab", null);
    get().setResults(resultsOf("other"));
    fail(new BackendError({ kind, message: "why" }));
    await done;
    expect(get().results?.title, kind).toBe("other");
    expect(get().notice?.text, kind).toBe(en[key].replace("{name}", "first.osab").replace("{reason}", kind === "stopped" ? en["msg.runStopped"] : "why"));
    expect(analyze, kind).toHaveBeenCalledTimes(1);
    expect(get().running).toBe(false);
  }
  expect(confirm).not.toHaveBeenCalled();
});
