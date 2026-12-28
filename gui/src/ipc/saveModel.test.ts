// Saving a model whose results the desktop app could not put in the place of those saved before: the model is saved
// under its name, the results stay on screen, the message says what happened, and closing still asks.

import { beforeEach, describe, expect, it, vi } from "vitest";

const target = "C:\\Jobs\\Tower\\tower.osab";
const invoke = vi.fn(async (_command: string, _args?: unknown): Promise<unknown> => undefined);
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: (command: string, args?: unknown) => invoke(command, args) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn(async () => target), open: vi.fn(), ask: vi.fn() }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

const { loadCase, loadMode, saveFile } = await import("../actions");
const { backend } = await import("./backend");
const { useStore } = await import("../state/store");
const { setLang } = await import("../i18n");
const get = useStore.getState;

const results = { cases: [], modal: null, notes: [] } as never;
const refuse = (error: unknown) => invoke.mockImplementation(async (command) => (command === "save_model" ? Promise.reject(error) : undefined));

beforeEach(() => {
  invoke.mockReset();
  setLang("en");
  useStore.setState({ results, dirty: true, notice: null, filePath: null, fileName: "Untitled.osab" });
});

describe("saving a model with its results in the desktop app", () => {
  it("is done when both are saved", async () => {
    await saveFile();
    expect(invoke.mock.calls.filter(([c]) => c === "save_model")).toHaveLength(1);
    expect(get()).toMatchObject({ dirty: false, filePath: target, fileName: "tower.osab" });
    expect(get().notice).toMatchObject({ text: "Saved tower.osab.", level: "info" });
  });

  it("says that a file of the old results is in use, and keeps the new ones", async () => {
    refuse({ kind: "results_held", message: "cannot replace C:\\Jobs\\Tower\\tower.results: Access is denied. (os error 5)" });
    await saveFile();
    expect(get()).toMatchObject({ dirty: true, filePath: target, fileName: "tower.osab" });
    expect(get().results).toBe(results);
    expect(get().notice?.level).toBe("error");
    expect(get().notice?.text).toBe("Saved tower.osab, but not its results: a file in the folder tower.results is in use and cannot be replaced now. Results saved earlier are unchanged, and those on screen can still be used. Save again in a moment.");
    // Again, to the same file, once the file is free.
    invoke.mockReset();
    await saveFile();
    expect(invoke.mock.calls.find(([c]) => c === "save_model")?.[1]).toMatchObject({ path: target, withResults: true });
    expect(get()).toMatchObject({ dirty: false, notice: { text: "Saved tower.osab." } });
  });

  it("gives any other reason in the message, in both languages", async () => {
    refuse({ kind: "results_not_saved", message: "cannot write a.bin: there is not enough space on the disk" });
    for (const [language, start] of [["en", "Saved tower.osab, but not its results: "], ["id", "tower.osab disimpan, tetapi hasilnya tidak: "]] as const) {
      setLang(language);
      await saveFile();
      expect(get().notice?.text.startsWith(`${start}cannot write a.bin: there is not enough space on the disk.`)).toBe(true);
      expect(get().dirty).toBe(true);
    }
  });

  it("says when the results in the folder are others now: they cannot be saved again, so closing does not ask", async () => {
    refuse({ kind: "results_replaced", message: "C:\\Jobs\\Tower\\tower.results: these results were replaced" });
    for (const [language, start] of [["en", "Saved tower.osab, but not its results: those saved with the file have been replaced"], ["id", "tower.osab disimpan, tetapi hasilnya tidak: hasil yang tersimpan bersama file ini sudah diganti"]] as const) {
      setLang(language);
      useStore.setState({ dirty: true });
      await saveFile();
      expect(get().notice).toMatchObject({ level: "error" });
      expect(get().notice?.text.startsWith(start)).toBe(true);
      expect(get().dirty).toBe(false);
    }
  });

  it("is not done at all when the model file could not be written", async () => {
    refuse({ kind: "io", message: "cannot save tower.osab" });
    await saveFile();
    expect(get()).toMatchObject({ dirty: true, filePath: null, fileName: "Untitled.osab" });
    expect(get().notice).toMatchObject({ text: "cannot save tower.osab", level: "error" });
  });
});

describe("values of results that were replaced by others", () => {
  const summary = { title: "", units: { force: "kN", length: "m" }, notes: [], cases: [{ id: "DEAD" }], geometry: { displacements: [], reactions: [], frames: [], links: [], shells: [] }, modal: { modes: [{ mode: 1 }], joints: [] } };

  it.each([["en", "The results saved with this file have been replaced or removed since it was opened"], ["id", "Hasil yang tersimpan bersama file ini sudah diganti atau dihapus"]] as const)("are not shown, and the message says to open the file again (%s)", async (language, start) => {
    setLang(language);
    invoke.mockImplementation(async (command) => {
      if (command === "open_model") return { model: get().model };
      if (command === "open_results") return summary;
      return Promise.reject({ kind: "results_replaced", message: "tower.results: these results were replaced" });
    });
    const opened = await backend.openModel(target);
    get().setResults(opened!.results!);
    const before = get().results;
    for (const ask of [() => loadCase("DEAD", ["primary"]), () => loadMode(1)]) {
      useStore.setState({ notice: null });
      await ask();
      expect(get().notice).toMatchObject({ level: "error" });
      expect(get().notice?.text.startsWith(start)).toBe(true);
      expect(get().results).toBe(before);
    }
  });
});
