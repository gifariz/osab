import { describe, expect, it } from "vitest";
import { withEnglishEditError } from "./modelText";
import { addLink, deleteLinkProperty, normalizeModel, rigidBodies, setLinkProperty, upsertLinkProperty } from "../model/ops";
import type { Model } from "../model/types";

function model(): Model {
  return normalizeModel({
    units: { force: "kN", length: "m" },
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 1, y: 0, z: 0 },
      { id: "3", x: 2, y: 0, z: 0 },
    ],
    links: [{ id: "K1", type: "linear", nodes: ["2", "1"], property: "P", angle: 15 }],
    link_properties: [{ id: "P", fixed: ["U1", "XX"], stiffness: { U2: 100 }, dj2: 0.5 }],
  });
}

describe("linear links", () => {
  it("are read with their property and angle, and are not rigid bodies", () => {
    const m = model();
    expect(m.links[0]).toEqual({ id: "K1", type: "linear", nodes: ["2", "1"], property: "P", angle: 15 });
    expect(m.link_properties).toEqual([{ id: "P", fixed: ["U1"], stiffness: { U2: 100 }, dj2: 0.5 }]);
    expect(rigidBodies(m)).toEqual([]);
  });

  it("keep their drawn ends; rigid links follow the end-order rule", () => {
    const lin = addLink(model(), "3", "2", "P");
    expect(lin.model.links.at(-1)).toEqual({ id: lin.id, type: "linear", nodes: ["3", "2"], property: "P" });
    const rig = addLink(model(), "3", "2");
    expect(rig.model.links.at(-1)).toMatchObject({ type: "rigid", nodes: ["2", "3"] });
    expect(withEnglishEditError(() => addLink(model(), "3", "2", "Nope"))).toThrow(/no link property/);
  });

  it("properties are added, renamed with their links, checked and deleted when unused", () => {
    let m = upsertLinkProperty(model(), "P", { id: "Q", fixed: ["R3"], stiffness: { U1: 5 } });
    expect(m.links[0].property).toBe("Q");
    expect(m.link_properties).toEqual([{ id: "Q", fixed: ["R3"], stiffness: { U1: 5 } }]);
    expect(withEnglishEditError(() => upsertLinkProperty(m, null, { id: "Z", fixed: ["U1"], stiffness: { U1: 1 } }))).toThrow(/fixed and a spring/);
    expect(() => upsertLinkProperty(m, null, { id: "Z", stiffness: { U1: -1 } })).toThrow();
    expect(withEnglishEditError(() => deleteLinkProperty(m, "Q"))).toThrow(/used by links K1/);
    m = setLinkProperty(m, ["K1"], null);
    expect(m.links[0]).toEqual({ id: "K1", type: "rigid", nodes: ["2", "1"] });
    m = deleteLinkProperty(m, "Q");
    expect(m.link_properties).toBeUndefined();
  });
});
