// The desktop app's summary of the kept results (its joints and members say what the numbers belong to) when a run ends
// after another model came on screen: it stays that model's.

import { beforeEach, describe, expect, it, vi } from "vitest";

type Call = (command: string, args?: Record<string, unknown>) => unknown;
const invoke = vi.fn<Call>();
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: async (c: string, a?: Record<string, unknown>) => invoke(c, a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn(), open: vi.fn(async () => "C:/b.osab"), ask: vi.fn() }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

const { backend } = await import("./backend");
const { newModel } = await import("../model/ops");

const model = newModel({ xSpacings: [6], ySpacings: [6], storyHeights: [4] });
/** Results with one buckling mode at one joint, named after their model. */
const summary = (joint: string) => ({ title: joint, units: { force: "kN", length: "m" }, notes: [], cases: [], buckling: [{ id: "B", joints: [joint], modes: [{ factor: 1 }] }] });
const shape = () => {
  const bytes = new Uint8Array(56);
  bytes.set(new TextEncoder().encode("OWB1"));
  return bytes.buffer;
};
/** The joint the window names for the values it gets. */
const named = async () => (await backend.bucklingShape(0, 0))[0].node;

/** A run of model A that ends when told to; B is a file with saved results. */
let end!: (v: unknown) => void;
beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((command) => {
    if (command === "analyze") return new Promise((r) => (end = r));
    if (command === "open_model") return structuredClone(model);
    if (command === "open_results") return summary("B");
    if (command === "result_buckling_shape") return shape();
    return undefined;
  });
});
const begin = async () => {
  const done = backend.analyze(model);
  await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith("analyze", expect.anything()));
  return done.then.bind(done);
};
const commands = () => invoke.mock.calls.map((c) => c[0]);

describe("a run of the desktop app", () => {
  it("that ends with its model on screen keeps its summary", async () => {
    const then = await begin();
    end(summary("A"));
    await then(() => undefined);
    expect(await named()).toBe("A");
  });

  it("that ends after another file was opened leaves that file's", async () => {
    const then = await begin();
    expect((await backend.openModel("C:/b.osab"))?.results?.title).toBe("B");
    end(summary("A"));
    await then(() => undefined);
    expect(await named()).toBe("B");
  });

  it("that ends after a new model came on screen leaves none", async () => {
    const then = await begin();
    await backend.leaveResults();
    end(summary("A"));
    await then(() => undefined);
    await expect(named()).rejects.toThrow();
  });
});

describe("a new model in the desktop app", () => {
  it("its run waits until the results before it are gone", async () => {
    let gone!: (v: unknown) => void;
    const real = invoke.getMockImplementation()!;
    invoke.mockImplementation((c, a) => (c === "leave_results" ? new Promise((r) => (gone = r)) : real(c, a)));
    void backend.leaveResults();
    const done = backend.analyze(model);
    await new Promise((r) => setTimeout(r, 20));
    expect(commands()).toEqual(["leave_results"]);
    gone(undefined);
    await vi.waitFor(() => expect(commands()).toContain("analyze"));
    end(summary("A"));
    await done;
    expect(await named()).toBe("A");
  });
});

describe("opening a file in the desktop app", () => {
  it("only for its definitions (New Model) leaves the results kept as they are", async () => {
    const then = await begin();
    end(summary("A"));
    await then(() => undefined);
    const f = await backend.openModel(undefined, false);
    expect(f?.name).toBe("b.osab");
    expect(f?.results).toBeUndefined();
    expect(commands()).not.toContain("open_results");
    expect(await named()).toBe("A");
  });

  it("values still on their way from the model before are not taken for the new one's", async () => {
    const then = await begin();
    end(summary("A"));
    await then(() => undefined);
    let send!: (v: unknown) => void;
    const real = invoke.getMockImplementation()!;
    invoke.mockImplementation((c, a) => (c === "result_buckling_shape" ? new Promise((r) => (send = r)) : real(c, a)));
    const asked = named();
    await backend.openModel("C:/b.osab");
    send(shape());
    await expect(asked).rejects.toThrow("not kept any more");
  });

  it("that fails at its results leaves those of the model on screen", async () => {
    const then = await begin();
    end(summary("A"));
    await then(() => undefined);
    const real = invoke.getMockImplementation()!;
    invoke.mockImplementation((c, a) => (c === "open_results" ? Promise.reject({ kind: "io", message: "cannot open" }) : real(c, a)));
    await expect(backend.openModel("C:/b.osab")).rejects.toThrow("cannot open");
    expect(await named()).toBe("A");
  });

  it("asks for its results last: a file the app cannot read leaves those kept", async () => {
    const then = await begin();
    end(summary("A"));
    await then(() => undefined);
    const real = invoke.getMockImplementation()!;
    invoke.mockImplementation((c, a) => (c === "open_model" ? { nodes: 5 } : real(c, a)));
    await expect(backend.openModel("C:/b.osab")).rejects.toThrow();
    expect(commands()).not.toContain("open_results");
    expect(await named()).toBe("A");
  });
});
