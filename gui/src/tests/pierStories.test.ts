// The stories a pier has by the form's rule are those the solver gives it forces at: on every benchmark with piers.

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { beforeAll, describe, expect, it } from "vitest";

import { WasmSolver } from "../ipc/wasm";
import { normalizeModel, pierStories } from "../model/ops";
import type { Results } from "../model/types";

const wasmFile = fileURLToPath(new URL("../ipc/osab.wasm", import.meta.url));
const benches = fileURLToPath(new URL("../../../tests/benchmarks/", import.meta.url));
const withPiers = readdirSync(benches)
  .filter((name) => existsSync(`${benches}${name}/model.json`))
  .map((name) => ({ name, text: readFileSync(`${benches}${name}/model.json`, "utf8") }))
  .filter(({ text }) => text.includes('"pier_labels"'));

let solver: WasmSolver;
beforeAll(async () => {
  if (!existsSync(wasmFile)) throw new Error("src/ipc/osab.wasm is missing. Build it first: npm run build:wasm");
  solver = await WasmSolver.load(readFileSync(wasmFile));
});

describe("the stories of a pier", () => {
  // A whole tower is solved: seconds on a busy computer.
  it.each(withPiers)("$name", ({ text }) => {
    const model = normalizeModel(JSON.parse(text));
    const reply = solver.call<Results>("analyze", model);
    if (!reply.ok) throw new Error(reply.error?.message);
    const solved = new Set((reply.ok.cases.flatMap((c) => c.pier_forces ?? []) as { pier: string; story: string }[]).map((p) => `${p.pier}\0${p.story}`));
    expect(solved.size).toBeGreaterThan(0);
    expect([...pierStories(model)].sort()).toEqual([...solved].sort());
  }, 60_000);
});
