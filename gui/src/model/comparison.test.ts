// Analyze > Other Options: the comparison rules as one box. The file keeps each
// rule's own key; the box sets or clears them all; a file with only some (or the chord over the flexible length) opens
// and saves unchanged and shows the box as mixed.

import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { savedFile } from "./test/savedFile";

import { withFileFormat } from "./io/normalize";
import { comparisonRulesOn, comparisonState, newModel, normalizeModel, setComparisonRules, setGeometricStiffness, setNamedMassSource, setSlabElement, setWallElement } from "./ops";
import type { Model } from "./types";

const repo = fileURLToPath(new URL("../../..", import.meta.url));
const model = () => newModel({ xSpacings: [6], ySpacings: [], storyHeights: [3] });

/** The comparison keys as a file has them (absent keys left out). */
function keys(file: Record<string, unknown>) {
  const sources = (file.mass_sources as { frame_mass?: unknown }[] | undefined) ?? (file.mass_source ? [file.mass_source as { frame_mass?: unknown }] : []);
  return {
    geometric_stiffness: (file.p_delta as { geometric_stiffness?: unknown } | undefined)?.geometric_stiffness,
    insertion_offsets: file.insertion_offsets,
    drilling_stiffness: file.drilling_stiffness,
    edge_ties: file.edge_ties,
    wall_poisson: file.wall_poisson,
    frame_mass: sources.map((s) => s.frame_mass).filter((f) => f !== undefined),
  };
}

describe("the comparison rules box", () => {
  it("a new model has it off; checking sets every rule's own key, unchecking clears them all", () => {
    const m = model();
    expect(comparisonState(m)).toBe("off");
    const on = setComparisonRules(m, true);
    expect(comparisonState(on)).toBe("on");
    expect(keys(savedFile(on) as unknown as Record<string, unknown>)).toEqual({
      geometric_stiffness: "chord-joint-to-joint",
      insertion_offsets: "drawing-only",
      drilling_stiffness: "off",
      edge_ties: "off",
      wall_poisson: "off",
      frame_mass: ["pieces"],
    });
    // Read back from the file: still all on.
    expect(comparisonState(normalizeModel(savedFile(on)))).toBe("on");
    // Unchecked: the model as before, no key written.
    const off = setComparisonRules(on, false);
    expect(comparisonState(off)).toBe("off");
    expect(off).toEqual(m);
  });

  it("the chord over the flexible length shows mixed and is replaced by the joint-to-joint chord when checked", () => {
    const m = setGeometricStiffness(model(), "chord-only");
    expect(comparisonState(m)).toBe("mixed");
    expect(comparisonRulesOn(m)).toEqual(["chordOnly"]);
    expect(normalizeModel(savedFile(m)).p_delta?.geometric_stiffness).toBe("chord-only");
    expect(setComparisonRules(m, true).p_delta?.geometric_stiffness).toBe("chord-joint-to-joint");
    expect(setComparisonRules(m, false).p_delta).toBeUndefined();
  });

  it("every mass source takes the frame mass at the pieces, each keeping its name and other fields", () => {
    let m: Model = setNamedMassSource(model(), null, { id: "A", lump_at_stories: false, frame_mass: "pieces" });
    m = setNamedMassSource(m, null, { id: "B", elements: false });
    expect(comparisonRulesOn(m)).toEqual(["framePiecesSome"]);
    expect(comparisonState(m)).toBe("mixed");
    const on = setComparisonRules(m, true);
    // The default source the list began with, then A and B.
    expect(on.mass_sources).toEqual([
      { id: "Default", frame_mass: "pieces" },
      { id: "A", lump_at_stories: false, frame_mass: "pieces" },
      { id: "B", elements: false, frame_mass: "pieces" },
    ]);
    expect(comparisonState(on)).toBe("on");
    const off = setComparisonRules(on, false);
    expect(off.mass_sources).toEqual([{ id: "Default" }, { id: "A", lump_at_stories: false }, { id: "B", elements: false }]);
    expect(comparisonState(off)).toBe("off");
  });

  const files = [
    ...readdirSync(join(repo, "examples")).map((f) => join(repo, "examples", f)),
    ...readdirSync(join(repo, "tests/benchmarks")).map((d) => join(repo, "tests/benchmarks", d, "model.json")),
  ];

  it.each(files)("%s: opened and saved, every comparison key as the file has it", (file) => {
    const raw = JSON.parse(readFileSync(file, "utf8"));
    const saved = savedFile(normalizeModel(raw)) as unknown as Record<string, unknown>;
    expect(keys(saved)).toEqual(keys(raw));
  });

  it("the benchmarks with one rule each open mixed, with that rule listed", () => {
    const one: Record<string, string> = {
      b81_chord_p_delta: "chordOnly",
      b82_offsets_drawing_only: "drawingOnly",
      b83_drilling_off: "noDrilling",
      b84_edge_ties_off: "noEdgeTies",
      b85_frame_mass_pieces: "framePieces",
      b86_wall_poisson_off: "noWallPoisson",
    };
    for (const [dir, rule] of Object.entries(one)) {
      const m = normalizeModel(JSON.parse(readFileSync(join(repo, "tests/benchmarks", dir, "model.json"), "utf8")));
      expect(comparisonState(m), dir).toBe("mixed");
      expect(comparisonRulesOn(m), dir).toEqual([rule]);
    }
  });

  it("wall_element and slab_element: read, written, omitted when off, untouched by comparison rules, version 5 when either on", () => {
    const base = model();
    expect(savedFile(base).version).toBe(1);
    expect("wall_element" in savedFile(base)).toBe(false);
    expect("slab_element" in savedFile(base)).toBe(false);

    // Turning either on writes "simplified" and sets version 5.
    const wOn = setWallElement(base, true);
    const wFile = savedFile(withFileFormat(wOn));
    expect(wFile.wall_element).toBe("simplified");
    expect("slab_element" in wFile).toBe(false);
    expect(wFile.version).toBe(5);
    expect(normalizeModel(wFile).wall_element).toBe("simplified");

    const sOn = setSlabElement(base, true);
    const sFile = savedFile(withFileFormat(sOn));
    expect(sFile.slab_element).toBe("simplified");
    expect("wall_element" in sFile).toBe(false);
    expect(sFile.version).toBe(5);
    expect(normalizeModel(sFile).slab_element).toBe("simplified");

    // Comparison rules box leaves both untouched (on stays on, off stays off).
    const both = setSlabElement(wOn, true);
    const compOn = setComparisonRules(both, true);
    expect(compOn.wall_element).toBe("simplified");
    expect(compOn.slab_element).toBe("simplified");
    const compOff = setComparisonRules(compOn, false);
    expect(compOff.wall_element).toBe("simplified");
    expect(compOff.slab_element).toBe("simplified");
    const compOnly = setComparisonRules(base, true);
    expect("wall_element" in savedFile(compOnly)).toBe(false);
    expect("slab_element" in savedFile(compOnly)).toBe(false);

    // Unticking both drops the keys and returns version to 1 when no other format-5 field is present.
    const bothOff = setSlabElement(setWallElement(both, false), false);
    const offFile = savedFile(withFileFormat(bothOff));
    expect("wall_element" in offFile).toBe(false);
    expect("slab_element" in offFile).toBe(false);
    expect(offFile.version).toBe(1);
  });
});
