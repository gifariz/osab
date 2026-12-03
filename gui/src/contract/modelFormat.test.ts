import { expect, it } from "vitest";

import { EXAMPLES, exampleModel } from "../examples/examples";
import { MODEL_FORMAT, normalizeModel } from "../model/io/normalize";
import { newModel } from "../model/ops/new";
import { checkFile, savedFile } from "../model/test/savedFile";

const benchmarks = import.meta.glob<string>("../../../tests/benchmarks/**/model.json", { eager: true, query: "?raw", import: "default" });
const examples = import.meta.glob<string>("../../../examples/**/*.{osab,json}", { eager: true, query: "?raw", import: "default" });

it("accepts every benchmark and example file, including its JSON when saved by the app", () => {
  expect(Object.keys(benchmarks).length).toBeGreaterThan(0);
  expect(Object.keys(examples).length).toBeGreaterThan(0);
  for (const [file, text] of Object.entries({ ...benchmarks, ...examples })) {
    const raw: unknown = JSON.parse(text);
    checkFile(raw, file);
    savedFile(normalizeModel(raw), file + " after saving");
  }
});

it("accepts a new drawing and every entry in Open Example", () => {
  savedFile(newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] }), "new drawing");
  for (const ex of EXAMPLES) savedFile(exampleModel(ex), ex.file);
});

it("checks legacy spellings and nested records", () => {
  const base = { materials: [], sections: [], nodes: [{ id: 1 }] };
  const frame = { id: 2, type: "frame", nodes: [1, "3"] };
  const load = { type: "point", element: 2, dir: "Z", p: -3, at: 1 };
  checkFile({ ...base, elements: [frame], load_cases: [{ id: 0, member_loads: [load] }] }, "older file");
  expect(() => checkFile({ ...base, version: MODEL_FORMAT + 1 })).toThrow();
  expect(() => checkFile({ ...base, frames: [], elements: [] })).toThrow();
  expect(() => checkFile({ ...base, frames: [{ ...frame, nodes: [1] }] })).toThrow();
  expect(() => checkFile({ ...base, load_cases: [{ id: 0, frame_loads: [{ ...load, p: "three" }] }] })).toThrow();
});

it.each([
  ["seismic", "asce7-16", { ss: 1, s1: 0.4, tl: 8, r: 8 }],
  ["seismic_spectrum", "asce7-22", { r: 8 }],
] as const)("requires a numeric importance factor in %s when reading a file", (field, auto, spec) => {
  const file = (record: object) => ({
    materials: [], sections: [], nodes: [],
    load_patterns: [{ id: "EX", type: "seismic", auto, [field]: record }],
  });
  const valid = file({ ...spec, ie: 1.25 });
  checkFile(valid);
  expect(savedFile(normalizeModel(valid)).load_patterns[0][field]?.ie).toBe(1.25);
  for (const record of [spec, { ...spec, ie: null }, { ...spec, ie: "1" }]) {
    expect(() => checkFile(file(record))).toThrow(/ie/);
    expect(() => normalizeModel(file(record))).toThrow(expect.objectContaining({ key: "err.fileSeismicIe", params: { id: "EX" } }));
  }
});
