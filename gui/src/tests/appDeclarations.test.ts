import { expect, it } from "vitest";

import backendSource from "../ipc/backend.ts?raw";
import * as sections from "../model/sections";

it("removes the unused I-section validator from the section calculators", () => {
  expect(sections).not.toHaveProperty("iSectionProblem");
});

it("attaches the mesh result documentation to MeshView", () => {
  const before = backendSource.split("export interface MeshView {")[0].trimEnd();
  expect(before.endsWith("*/")).toBe(true);
  expect(before.slice(before.lastIndexOf("/**"))).toMatch(/mesh/i);
});
