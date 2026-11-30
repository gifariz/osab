// Walk-through item 12 (2026-11-29): the status bar's selection is singular for one ("1 frame"), and Cracking
// Settings gives the bar modulus' default in the model's display unit, the one beside the field.

import { describe, expect, it } from "vitest";

import { unitFormat } from "../units/display";
import { modulusLabel } from "./dialogs/CrackingDialogs";
import { selectionText } from "./StatusBar";

describe("wording", () => {
  it("the selection in the status bar: one joint, one frame, one area", () => {
    expect(selectionText({ nodes: ["1", "2", "3", "4", "5", "6"], frames: ["F1"], links: [], areas: ["A1", "A2"] })).toBe("6 joints, 1 frame, 2 areas selected");
    expect(selectionText({ nodes: ["1"], frames: [], links: ["L1"], areas: ["A1"] })).toBe("1 joint, 0 frames, 1 link, 1 area selected");
  });

  it("the bar modulus' default (29,000 ksi) in the unit beside the field", () => {
    expect(modulusLabel(unitFormat("SI"))).toBe("Bar modulus (blank = 199,948 MPa)");
    expect(modulusLabel(unitFormat("US"))).toBe("Bar modulus (blank = 29,000,000 lb/in²)");
    expect(modulusLabel(unitFormat("MKS"))).toBe("Bar modulus (blank = 20,389 kgf/mm²)");
  });
});
