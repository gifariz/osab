import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

import { getLang, setLang } from "../i18n";
import { errorText } from "../i18n/editError";
import { RESULT_KINDS } from "../model/types";
import { decodeKind, fromSummary, kindsOfCase, plain, withKind, type Geometry, type ResultsSummary } from "./resultCases";

const fixture = (name: string) => new URL(`./fixtures/${name}`, import.meta.url);

it("decodes all five Rust result blocks using the desktop summary", () => {
  const summary: ResultsSummary = JSON.parse(readFileSync(fixture("summary.json"), "utf8"));
  const results = fromSummary(summary);
  expect(results.cases.map((c) => c.id)).toEqual(["L"]);
  expect(results.cases[0].pending).toBe(true);
  expect(kindsOfCase(results, results.cases[0])).toEqual(RESULT_KINDS);
  for (const kind of RESULT_KINDS) {
    const block = Uint8Array.from(readFileSync(fixture(`${kind}.bin`))).buffer;
    const expected: unknown = JSON.parse(readFileSync(fixture(`${kind}.json`), "utf8"));
    expect(plain(decodeKind(block, kind, summary.geometry)), kind).toStrictEqual(expected);
  }
});

it("loads frame and link forces from the same Rust result block", () => {
  const summary: ResultsSummary = JSON.parse(readFileSync(fixture("links/summary.json"), "utf8"));
  const results = fromSummary(summary);
  const pending = results.cases[0];
  expect(pending.has_links).toBe(true);
  expect(kindsOfCase(results, pending)).toContain("frames");

  const block = Uint8Array.from(readFileSync(fixture("links/frames.bin"))).buffer;
  const values = withKind(pending, "frames", decodeKind(block, "frames", summary.geometry));
  const expected: unknown = JSON.parse(readFileSync(fixture("links/frames.json"), "utf8"));
  expect(plain({ frames: values.frames, links: values.links })).toStrictEqual(expected);
  expect(values.frames.map((f) => f.element)).toEqual(["B1"]);
  expect(values.links?.map((l) => l.element)).toEqual(["K1"]);
  expect(Math.abs(values.links?.[0].stations[0].P ?? 0)).toBeCloseTo(7);
});

function readShells(block: ArrayBuffer, geometry?: Geometry) {
  try {
    return decodeKind(block, "shells", geometry);
  } catch (e) {
    throw new Error(errorText(e));
  }
}

it.each([
  ["en", "shell forces", "member forces"],
  ["id", "gaya shell", "gaya batang"],
] as const)("refuses a block of another kind and names both kinds in %s", (lang, expected, received) => {
  const summary: ResultsSummary = JSON.parse(readFileSync(fixture("summary.json"), "utf8"));
  const block = Uint8Array.from(readFileSync(fixture("frames.bin"))).buffer;
  const previous = getLang();
  setLang(lang);
  try {
    expect(() => readShells(block, summary.geometry)).toThrow(new RegExp(`${expected}.*${received}`));
  } finally {
    setLang(previous);
  }
});

it("refuses an unknown or missing kind byte before reading the result values", () => {
  const block = Uint8Array.from(readFileSync(fixture("shells.bin")));
  block[4] = 255;
  expect(() => readShells(block.slice(0, 5).buffer)).toThrow(/shell forces.*255/);
  expect(() => readShells(block.slice(0, 4).buffer)).toThrow(/kind byte/);
});
