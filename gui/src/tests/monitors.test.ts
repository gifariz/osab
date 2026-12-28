// @vitest-environment happy-dom
// Monitors in the app: read and
// written back as the file gives them (the app dropped them before), file format 3 when used, the named commands
// `monitor.set` and `monitor.delete` with the solver's checks, the model check, and renamed joints carried.

import { createElement } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { describe, expect, it } from "vitest";

import { applyCommand } from "../commands/registry";
import { editErrorText } from "../i18n/editError";
import { checkModel } from "../model/check";
import {
  availableMonitorKinds,
  hasDirectHistory,
  hingeMeasuresFor,
  isControlMonitor,
  linkPlasticMeasures,
  monitorProblem,
} from "../model/monitors";
import { EditError, fileFormat, normalizeModel, setLoadCase } from "../model/ops";
import { renameObjects } from "../model/relabel";
import type { Model, Monitor } from "../model/types";
import { useStore } from "../state/store";
import { MonitorsDialog, measureText } from "../ui/dialogs/MonitorDialogs";

/** The solver's test model of every measure (solver/tests/monitors_format.rs). */
const MONITORS = [
  { id: "roof", joint: "2", dof: "UX" },
  { id: "drift", story_drift: { story: "S1", direction: "X" } },
  { id: "shear", base: "FX" },
  { id: "gap", link: "L", measure: "deformation.U1" },
  { id: "axial", link: "L", measure: "force.P" },
  { id: "gauge", strain: { joints: ["2", "3"] } },
  { id: "twist", terms: [{ joint: "2", dof: "UX" }, { joint: "3", dof: "UX", factor: -1 }] },
];

const raw = (monitors?: unknown[]) => ({
  version: monitors ? 3 : 1,
  units: { force: "kN", length: "m" },
  materials: [{ id: "S", E: 200e6, nu: 0.3 }],
  sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
  nodes: [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 0, y: 0, z: 3 },
    { id: "3", x: 1, y: 0, z: 3 },
  ],
  frames: [{ id: "C", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
  supports: [{ node: "1", fix: "fixed" }],
  links: [{ id: "L", type: "linear", nodes: ["2", "3"], property: "P" }],
  link_properties: [{ id: "P", stiffness: { U1: 1000, U2: 1000, U3: 1000, R1: 10, R2: 10, R3: 10 } }],
  stories: [
    { id: "Base", z: 0 },
    { id: "S1", z: 3 },
  ],
  load_patterns: [{ id: "LAT", type: "other", node_loads: [{ node: "3", fx: 1 }] }],
  load_cases: [{ id: "LAT", loads: [{ pattern: "LAT", scale: 1 }] }],
  ...(monitors ? { monitors } : {}),
});

const refused = (f: () => unknown, key: string, problem?: string) => {
  let e: unknown;
  try {
    f();
  } catch (x) {
    e = x;
  }
  expect(e, key).toBeInstanceOf(EditError);
  expect((e as EditError).key).toBe(key);
  if (problem) expect(JSON.stringify((e as EditError).params)).toContain(problem);
  expect(editErrorText(e as EditError, "en")).not.toMatch(/err\./);
  expect(editErrorText(e as EditError, "id")).not.toMatch(/err\./);
};

describe("monitors are read and written as the file gives them", () => {
  it("keeps every measure exactly, and needs file format 3", () => {
    const m = normalizeModel(raw(MONITORS));
    expect(JSON.parse(JSON.stringify(m.monitors))).toEqual(MONITORS);
    expect(fileFormat(m)).toBe(3);
    // Saved and opened again: the same monitors.
    const again = normalizeModel(JSON.parse(JSON.stringify({ ...m, version: fileFormat(m) })));
    expect(again.monitors).toEqual(m.monitors);
    for (const mon of m.monitors!) expect(monitorProblem(m, mon)).toBeNull();
  });

  it("leaves a model without monitors as it was (no field, its own format)", () => {
    const m = normalizeModel(raw());
    expect("monitors" in m).toBe(false);
    expect(fileFormat(m)).toBe(1);
    expect(JSON.stringify(normalizeModel(raw([])))).toBe(JSON.stringify(m));
  });

  it("writes a factor of 1 as the solver does (left out) and ids as text", () => {
    const m = normalizeModel(raw([{ id: 7, terms: [{ joint: 2, dof: "UY", factor: 1 }] }]));
    expect(m.monitors).toEqual([{ id: "7", terms: [{ joint: "2", dof: "UY" }] }]);
  });
});

describe("the monitor commands", () => {
  const m0 = normalizeModel(raw());

  it("add, rename, edit and delete through named commands", () => {
    let m: Model = m0;
    for (const mon of MONITORS) m = applyCommand(m, "monitor.set", { oldId: null, monitor: mon as Monitor });
    expect(m.monitors!.map((x) => x.id)).toEqual(MONITORS.map((x) => x.id));
    m = applyCommand(m, "monitor.set", { oldId: "roof", monitor: { id: "roof-ux", joint: "3", dof: "UX" } });
    expect(m.monitors![0]).toEqual({ id: "roof-ux", joint: "3", dof: "UX" });
    for (const mon of m.monitors!) m = applyCommand(m, "monitor.delete", { id: mon.id });
    expect("monitors" in m).toBe(false);
    expect(JSON.stringify(m)).toBe(JSON.stringify(m0));
  });

  it("refuses what the solver refuses, naming the monitor", () => {
    const set = (monitor: Monitor, m: Model = m0) => () => applyCommand(m, "monitor.set", { oldId: null, monitor });
    refused(set({ id: " " , joint: "2", dof: "UX" }), "err.giveName");
    const one = applyCommand(m0, "monitor.set", { oldId: null, monitor: { id: "a", base: "FX" } });
    refused(set({ id: "a", base: "FY" }, one), "err.nameExists");
    refused(() => applyCommand(one, "monitor.delete", { id: "b" }), "err.unknownMonitor");
    refused(set({ id: "x", joint: "2" }), "err.monitor", "err.monitorJointDof");
    refused(set({ id: "x", link: "L" }), "err.monitor", "err.monitorLinkMeasure");
    refused(set({ id: "x" }), "err.monitor", "err.monitorNoMeasure");
    refused(set({ id: "x", base: "FX", joint: "2", dof: "UX" }), "err.monitor", "err.monitorTwoMeasures");
    refused(set({ id: "x", joint: "9", dof: "UX" }), "err.monitor", "err.monitorJoint");
    refused(set({ id: "x", story_drift: { story: "S9", direction: "X" } }), "err.monitor", "err.monitorStory");
    refused(set({ id: "x", link: "K", measure: "force.P" }), "err.monitor", "err.monitorLink");
    refused(set({ id: "x", strain: { joints: ["2", "2"] } }), "err.monitor", "err.monitorStrain");
    refused(set({ id: "x", terms: [] }), "err.monitor", "err.monitorNoTerms");
    refused(set({ id: "x", terms: [{ joint: "2", dof: "UX", factor: NaN }] }), "err.monitor", "err.monitorFactor");
    refused(set({ id: "x", base: "FQ" as never }), "err.monitor", "err.monitorValue");
    refused(() => applyCommand(m0, "monitor.set", { oldId: null, monitor: (() => 0) as never }), "err.commandArgs");
  });
});

describe("monitors elsewhere in the app", () => {
  it("the model check names a monitor whose joint is gone", () => {
    const m = normalizeModel(raw(MONITORS));
    expect(checkModel(m).filter((i) => JSON.stringify(i.message).includes("chk.monitor"))).toEqual([]);
    const gone = { ...m, monitors: [...m.monitors!, { id: "lost", joint: "99", dof: "UZ" as const }] };
    const issues = checkModel(gone).filter((i) => JSON.stringify(i.message).includes("chk.monitor"));
    expect(issues).toHaveLength(1);
    expect(issues[0].level).toBe("error");
    expect(JSON.stringify(issues[0].message)).toContain("lost");
  });

  it("renamed joints and links are carried into the monitors", () => {
    const m = normalizeModel(raw(MONITORS));
    const r = renameObjects(m, { nodes: new Map([["2", "20"], ["3", "30"]]), frames: new Map(), links: new Map([["L", "K1"]]), areas: new Map() });
    expect(r.monitors![0]).toEqual({ id: "roof", joint: "20", dof: "UX" });
    expect(r.monitors![3]).toEqual({ id: "gap", link: "K1", measure: "deformation.U1" });
    expect(r.monitors![5].strain).toEqual({ joints: ["20", "30"] });
    expect(r.monitors![6].terms!.map((x) => x.joint)).toEqual(["20", "30"]);
  });

  it("each measure has a short text for lists and plot axes", () => {
    const m = normalizeModel(raw(MONITORS));
    expect(m.monitors!.map((mon) => measureText(mon, m))).toEqual(["2 UX", "S1 drift X", "base FX", "L deformation.U1", "L force.P", "strain 2-3", "2 UX − 3 UX"]);
  });
});

describe("a4 monitors: kinematics, plastic link, wall fiber and frame hinge", () => {
  const a4Raw = (monitors?: unknown[], opts: { direct?: boolean; wallReinf?: "area" | "section" | "none"; hinges?: boolean; plasticLink?: boolean } = {}) => {
    const direct = opts.direct ?? true;
    const wallReinf = opts.wallReinf ?? "section";
    const hinges = opts.hinges ?? true;
    const plasticLink = opts.plasticLink ?? true;
    return {
      version: 5,
      units: { force: "kN", length: "m" },
      materials: [
        { id: "C", E: 25e6, nu: 0.2 },
        { id: "S", E: 200e6, nu: 0.3 },
      ],
      sections: [{ id: "R", A: 0.09, I22: 6e-4, I33: 6e-4, J: 1e-3 }],
      area_sections: [
        {
          id: "WSEC",
          type: "shell-thin",
          thickness: 0.25,
          material: "C",
          ...(wallReinf === "section" ? { wall_reinforcement: { steel: "S", rho_v: 0.005, strips: 8 } } : {}),
        },
      ],
      hinge_properties: [
        {
          id: "HM3",
          direction: "M3",
          law: "plastic",
          yield_positive: 100,
          elastic_stiffness: 50000,
          post_yield_ratio: 0.02,
          hardening: "kinematic",
        },
      ],
      nodes: [
        { id: "1", x: 0, y: 0, z: 0 },
        { id: "2", x: 0, y: 0, z: 3 },
        { id: "3", x: 2, y: 0, z: 0 },
        { id: "4", x: 2, y: 0, z: 3 },
      ],
      frames: [
        {
          id: "C1",
          type: "frame",
          nodes: ["1", "2"],
          material: "C",
          section: "R",
          ...(hinges ? { hinges: [{ at: 0, property: "HM3" }, { at: 1, property: "HM3" }] } : {}),
        },
      ],
      areas: [
        {
          id: "W1",
          nodes: ["1", "3", "4", "2"],
          section: "WSEC",
          ...(wallReinf === "area" ? { wall_reinforcement: { steel: "S", rho_v: 0.006, strips: 8 } } : {}),
        },
      ],
      links: [{ id: "L1", type: "linear", nodes: ["2", "4"], property: "LP" }],
      link_properties: [
        {
          id: "LP",
          stiffness: { U1: 1000, U2: 1000, U3: 1000, R1: 10, R2: 10, R3: 10 },
          ...(plasticLink
            ? {
                nonlinear: {
                  U1: { law: "plastic", points: [[-1, -50], [0, 0], [1, 50]], hysteresis: "kinematic" },
                  R3: { law: "plastic", points: [[-1, -20], [0, 0], [1, 20]], hysteresis: "kinematic" },
                },
              }
            : {}),
        },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "3", fix: "fixed" }],
      time_functions: [{ id: "TF", dt: 0.02, values: [0, 1, 0] }],
      load_patterns: [{ id: "LAT", type: "other", node_loads: [{ node: "2", fx: 1 }] }],
      load_cases: [{ id: "PUSH", type: "nonlinear-static", loads: [{ pattern: "LAT", scale: 1 }] }],
      ...(direct
        ? {
            history_cases: [
              {
                id: "TH",
                type: "direct",
                loads: [{ ground: "UX", function: "TF", scale: 1 }],
                output: { count: 2, dt: 0.02 },
              },
            ],
          }
        : {}),
      ...(monitors ? { monitors } : {}),
    };
  };

  it("round-trips every a4 monitor kind and unknown fields losslessly at format 5", () => {
    const a4Monitors = [
      { id: "disp", joint: "2", dof: "UX" },
      { id: "vel", joint: "2", dof: "UX", measure: "velocity", note: "keep-me" },
      { id: "acc", joint: "2", dof: "RZ", measure: "acceleration" },
      { id: "lp", link: "L1", measure: "plastic.U1" },
      { id: "fc", wall: "W1", measure: "fiber.concrete_compression" },
      { id: "ft", wall: "W1", measure: "fiber.concrete_tension" },
      { id: "sc", wall: "W1", measure: "fiber.steel_compression" },
      { id: "st", wall: "W1", measure: "fiber.steel_tension" },
      { id: "hp", frame: "C1", hinge: 0, measure: "plastic.R3" },
    ];
    const m = normalizeModel(a4Raw(a4Monitors));
    expect(JSON.parse(JSON.stringify(m.monitors))).toEqual(a4Monitors);
    expect(fileFormat(m)).toBe(5);
    for (const mon of m.monitors!) expect(monitorProblem(m, mon)).toBeNull();
    // Each new kind alone requires format 5.
    for (const mon of a4Monitors.slice(1)) {
      const one = normalizeModel(a4Raw([mon], { direct: true }));
      expect(fileFormat(one)).toBe(5);
    }
    // Text formatting for lists and plot axes.
    expect(measureText(m.monitors![1], m)).toBe("2 UX velocity");
    expect(measureText(m.monitors![4], m)).toBe("W1 fiber.concrete_compression");
    expect(measureText(m.monitors![8], m)).toBe("C1 @ 0 plastic.R3");
  });

  it("enforces show/hide rules for direct history, wall reinforcement, plastic links, and frame hinges", () => {
    const bare = normalizeModel(a4Raw([], { direct: false, wallReinf: "none", hinges: false, plasticLink: false }));
    expect(hasDirectHistory(bare)).toBe(false);
    expect(availableMonitorKinds(bare)).not.toContain("fiber");
    expect(availableMonitorKinds(bare)).not.toContain("hinge");
    expect(linkPlasticMeasures(bare, "L1")).toEqual([]);

    // Editing an existing invalid kind still keeps that kind visible in the selector.
    expect(availableMonitorKinds(bare, "fiber")).toContain("fiber");
    expect(availableMonitorKinds(bare, "hinge")).toContain("hinge");

    const full = normalizeModel(a4Raw([], { direct: true, wallReinf: "area", hinges: true, plasticLink: true }));
    expect(hasDirectHistory(full)).toBe(true);
    expect(availableMonitorKinds(full)).toContain("fiber");
    expect(availableMonitorKinds(full)).toContain("hinge");
    expect(linkPlasticMeasures(full, "L1")).toEqual(["plastic.U1", "plastic.R3"]);
    expect(hingeMeasuresFor(full, "C1", 0)).toEqual(["deformation.R3", "plastic.R3", "force.M3"]);
  });

  it("refuses every invalid a4 monitor mirroring the solver", () => {
    const m = normalizeModel(a4Raw([]));
    const noDirect = normalizeModel(a4Raw([], { direct: false }));
    const noReinf = normalizeModel(a4Raw([], { wallReinf: "none" }));
    const set = (monitor: Monitor, target: Model = m) => () => applyCommand(target, "monitor.set", { oldId: null, monitor });

    refused(set({ id: "v", joint: "2", dof: "UX", measure: "velocity" }, noDirect), "err.monitor", "err.monitorDirectHistory");
    refused(set({ id: "a", joint: "2", dof: "UX", measure: "acceleration" }, noDirect), "err.monitor", "err.monitorDirectHistory");
    refused(set({ id: "jm", joint: "2", dof: "UX", measure: "force.P" }), "err.monitor", "err.monitorJointMeasure");
    refused(set({ id: "kj", measure: "velocity" }), "err.monitor", "err.monitorKinematicsJoint");
    refused(set({ id: "wf", wall: "W9", measure: "fiber.concrete_compression" }), "err.monitor", "err.monitorWall");
    refused(set({ id: "wr", wall: "W1", measure: "fiber.concrete_compression" }, noReinf), "err.monitor", "err.monitorWallReinforcement");
    refused(set({ id: "wm", wall: "W1", measure: "force.P" }), "err.monitor", "err.monitorWallMeasure");
    refused(set({ id: "hf", frame: "C9", hinge: 0, measure: "plastic.R3" }), "err.monitor", "err.monitorFrame");
    refused(set({ id: "hi", frame: "C1", hinge: 2, measure: "plastic.R3" }), "err.monitor", "err.monitorHingeIndex");
    refused(set({ id: "hh", frame: "C1", measure: "plastic.R3" }), "err.monitor", "err.monitorFrameHinge");
  });

  it("shows the problem in the list and form when a monitor becomes invalid after another edit", () => {
    const broken = normalizeModel(
      a4Raw(
        [
          { id: "vel", joint: "2", dof: "UX", measure: "velocity" },
          { id: "fib", wall: "W1", measure: "fiber.concrete_compression" },
          { id: "hng", frame: "C1", hinge: 0, measure: "plastic.R3" },
        ],
        { direct: false, wallReinf: "none", hinges: false },
      ),
    );
    expect(monitorProblem(broken, broken.monitors![0])?.key).toBe("err.monitorDirectHistory");
    expect(monitorProblem(broken, broken.monitors![1])?.key).toBe("err.monitorWallReinforcement");
    expect(monitorProblem(broken, broken.monitors![2])?.key).toBe("err.monitorHingeIndex");

    useStore.getState().load(broken, "broken.json", null);
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    try {
      flushSync(() => root.render(createElement(MonitorsDialog)));
      const options = [...host.querySelectorAll("select[aria-label='Monitor names'] option")].map((o) => o.textContent);
      expect(options[0]).toContain("vel —");
      expect(options[0]).toContain("direct-integration");
      expect(options[1]).toContain("fib —");
      expect(options[1]).toContain("wall reinforcement");
      expect(options[2]).toContain("hng —");
      expect(options[2]).toContain("0 hinge");
      expect(host.querySelector("p.error")?.textContent).toContain("Monitor vel:");
    } finally {
      root.unmount();
      host.remove();
    }
  });

  it("accepts fiber monitors for pushover displacement control, and refuses velocity, acceleration, and hinge", () => {
    const m = normalizeModel(
      a4Raw([
        { id: "disp", joint: "2", dof: "UX" },
        { id: "vel", joint: "2", dof: "UX", measure: "velocity" },
        { id: "acc", joint: "2", dof: "UX", measure: "acceleration" },
        { id: "fib", wall: "W1", measure: "fiber.concrete_compression" },
        { id: "hng", frame: "C1", hinge: 0, measure: "plastic.R3" },
      ]),
    );
    expect(m.monitors!.map(isControlMonitor)).toEqual([true, false, false, true, false]);

    const withFiber = setLoadCase(m, "PUSH", {
      ...m.load_cases[0],
      nonlinear: { control: { type: "displacement", monitor: "fib", target: -0.002 } },
    });
    expect(withFiber.load_cases[0].nonlinear?.control).toEqual({ type: "displacement", monitor: "fib", target: -0.002 });

    for (const badId of ["vel", "acc", "hng"]) {
      refused(
        () =>
          setLoadCase(m, "PUSH", {
            ...m.load_cases[0],
            nonlinear: { control: { type: "displacement", monitor: badId, target: 0.01 } },
          }),
        "err.controlMonitorKind",
      );
    }
  });

  it("carries renamed walls and frames into fiber and hinge monitors", () => {
    const m = normalizeModel(
      a4Raw([
        { id: "fib", wall: "W1", measure: "fiber.steel_tension" },
        { id: "hng", frame: "C1", hinge: 0, measure: "plastic.R3" },
      ]),
    );
    const r = renameObjects(m, {
      nodes: new Map(),
      frames: new Map([["C1", "M9"]]),
      links: new Map(),
      areas: new Map([["W1", "A9"]]),
    });
    expect(r.monitors![0]).toEqual({ id: "fib", wall: "A9", measure: "fiber.steel_tension" });
    expect(r.monitors![1]).toEqual({ id: "hng", frame: "M9", hinge: 0, measure: "plastic.R3" });
  });
});
