import { describe, expect, it } from "vitest";

import {
  defaultHingePoints,
  defaultPlasticPoints,
  hingePreviewCurve,
  validateHingeSide,
  validatePlasticPoints,
} from "./hingeLaws";
import {
  EditError,
  deleteHingeProperty,
  newModel,
  setFrameHinges,
  upsertHingeProperty,
  upsertLinkProperty,
} from "./ops";
import type { HingeProperty, LinkProperty, Model } from "./types";

const blankModel = () => newModel({ xSpacings: [4], ySpacings: [4], storyHeights: [3] });

function frameModel(): Model {
  const m = blankModel();
  m.nodes = [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 4, y: 0, z: 0 },
    { id: "3", x: 8, y: 0, z: 0 },
    { id: "4", x: 12, y: 0, z: 0 },
  ];
  const mat = m.materials[0].id;
  const sec = m.sections[0].id;
  m.frames = [
    { id: "F1", type: "frame", nodes: ["1", "2"], material: mat, section: sec },
    { id: "T1", type: "truss", nodes: ["2", "3"], material: mat, section: sec },
    { id: "N1", type: "frame", nodes: ["3", "4"], material: mat, section: "" },
  ];
  return m;
}

describe("validatePlasticPoints", () => {
  it("accepts valid default plastic backbones", () => {
    expect(validatePlasticPoints(defaultPlasticPoints("U1"))).toBe(true);
    expect(validatePlasticPoints(defaultPlasticPoints("R3"))).toBe(true);
  });

  it("rejects missing origin, wrong order, one-sided, wrong sign, or zero first force", () => {
    expect(validatePlasticPoints([[-1, -10], [1, 10]])).toBe(false); // no (0, 0)
    expect(validatePlasticPoints([[-1, -10], [0, 0], [0, 5], [1, 10]])).toBe(false); // non-increasing
    expect(validatePlasticPoints([[0, 0], [1, 10]])).toBe(false); // no negative side
    expect(validatePlasticPoints([[-1, -10], [0, 0]])).toBe(false); // no positive side
    expect(validatePlasticPoints([[-1, 10], [0, 0], [1, 10]])).toBe(false); // wrong negative sign
    expect(validatePlasticPoints([[-1, -10], [0, 0], [1, -10]])).toBe(false); // wrong positive sign
    expect(validatePlasticPoints([[-2, -10], [-1, 0], [0, 0], [1, 10]])).toBe(false); // zero first force
    expect(validatePlasticPoints([[-1, -10], [0, 0], [1, 0], [2, 10]])).toBe(false); // zero first force
  });
});

describe("validateHingeSide", () => {
  it("accepts valid B-C-D-E with vertical drop", () => {
    expect(validateHingeSide(defaultHingePoints())).toBe(true);
    expect(validateHingeSide([[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]])).toBe(true);
    expect(validateHingeSide([[0, -100], [-0.02, -110], [-0.02, -20], [-0.04, -20]], true)).toBe(true);
  });

  it("rejects non-positive B force, non-positive C deform, decreasing deform, or bad drops", () => {
    expect(validateHingeSide([[0, 0], [0.02, 1], [0.02, 0.2], [0.04, 0.2]])).toBe(false);
    expect(validateHingeSide([[0, 1], [0, 1.1], [0.02, 0.2], [0.04, 0.2]])).toBe(false);
    expect(validateHingeSide([[0, 1], [0.02, 1.1], [0.01, 0.2], [0.04, 0.2]])).toBe(false);
    expect(validateHingeSide([[0, 1], [0.02, 1.1], [0.02, 1.2], [0.04, 0.2]])).toBe(false); // upward drop
    expect(validateHingeSide([[0, 1], [0.02, 1.1], [0.02, 0.5], [0.02, 0.2]])).toBe(false); // double drop
    expect(validateHingeSide([[0, 1], [0.02, 1.1], [0.02, 0.2], [0.02001, 0.2]])).toBe(false); // E too close
  });

  it("builds symmetric and asymmetric preview curves", () => {
    const sym = hingePreviewCurve([[0, 1], [0.02, 1.25]], undefined, 1, 100);
    expect(sym).toEqual([[-0.02, -125], [0, -100], [0, 0], [0, 100], [0.02, 125]]);
    const asym = hingePreviewCurve([[0, 1], [0.02, 1.25]], [[0, 0.8], [0.03, 0.9]], 1, 100);
    expect(asym).toEqual([[-0.03, -90], [0, -80], [0, 0], [0, 100], [0.02, 125]]);
  });
});

describe("upsertLinkProperty and upsertHingeProperty preserve unshown fields", () => {
  it("keeps unshown fields and plastic limits/static_stops on LinkProperty edit", () => {
    let m = blankModel();
    const initial = {
      id: "LP1",
      stiffness: { U2: 1000 },
      nonlinear: {
        U2: {
          law: "plastic" as const,
          points: defaultPlasticPoints("U2"),
          hysteresis: "kinematic" as const,
          limits: { IO: 0.005, LS: 0.015 },
          static_stops: [{ at: 0.02, kind: "drop" }],
        },
      },
      extra_tag: "keep-me",
    } as LinkProperty & { extra_tag?: string };
    m.link_properties = [initial];

    // Re-apply without limits (simulating dialog when model has no limit_states)
    const edited: LinkProperty = {
      id: "LP1",
      stiffness: { U2: 2000 },
      nonlinear: {
        U2: {
          law: "plastic",
          points: defaultPlasticPoints("U2"),
          hysteresis: "takeda",
        },
      },
    };
    m = upsertLinkProperty(m, "LP1", edited);
    const saved = m.link_properties![0] as LinkProperty & { extra_tag?: string };
    expect(saved.stiffness?.U2).toBe(2000);
    expect(saved.extra_tag).toBe("keep-me");
    const law = saved.nonlinear?.U2;
    expect(law?.law).toBe("plastic");
    if (law?.law === "plastic") {
      expect(law.hysteresis).toBe("takeda");
      expect(law.limits).toEqual({ IO: 0.005, LS: 0.015 });
      expect(law.static_stops).toEqual([{ at: 0.02, kind: "drop" }]);
    }
  });

  it("keeps unshown fields and limits on HingeProperty edit and blocks delete while in use", () => {
    let m = frameModel();
    const initial = {
      id: "H1",
      type: "moment-rotation" as const,
      direction: "M3" as const,
      relative: { moment: true },
      yield: { moment: 200 },
      points: defaultHingePoints(),
      hysteresis: "kinematic" as const,
      limits: { IO: 0.01, CP: 0.03 },
      extra_meta: "preserve-this",
    } as HingeProperty & { extra_meta?: string };
    m.hinge_properties = [initial];

    // Edit without passing limits (simulating dialog when model has no limit_states)
    const edited: HingeProperty = {
      id: "H1",
      direction: "M3",
      relative: { moment: true },
      yield: { moment: 250 },
      points: defaultHingePoints(),
      hysteresis: "pivot",
      pivot: { alpha1: 10, alpha2: 10, beta1: 0.5, beta2: 0.5, eta: 0 },
    };
    m = upsertHingeProperty(m, "H1", edited);
    const saved = m.hinge_properties![0] as HingeProperty & { extra_meta?: string };
    expect(saved.yield?.moment).toBe(250);
    expect(saved.pivot).toEqual({ alpha1: 10, alpha2: 10, beta1: 0.5, beta2: 0.5, eta: 0 });
    expect(saved.limits).toEqual({ IO: 0.01, CP: 0.03 });
    expect(saved.extra_meta).toBe("preserve-this");

    // Assign to F1, then verify rename updates frame and delete is blocked
    m = setFrameHinges(m, ["F1"], [{ property: "H1", at: 0 }]).model;
    expect(() => deleteHingeProperty(m, "H1")).toThrow(EditError);
    m = upsertHingeProperty(m, "H1", { ...edited, id: "H1_REN" });
    expect(m.frames[0].hinges?.[0].property).toBe("H1_REN");
    m = setFrameHinges(m, ["F1"], []).model;
    m = deleteHingeProperty(m, "H1_REN");
    expect(m.hinge_properties).toBeUndefined();
  });
});

describe("setFrameHinges validation", () => {
  it("validates at range, duplicate direction at same at, relative yield, skipped truss/null, and released ends", () => {
    let m = frameModel();
    m = upsertHingeProperty(m, null, {
      id: "HM3",
      direction: "M3",
      relative: { moment: true },
      points: defaultHingePoints(),
      hysteresis: "kinematic",
    });
    m = upsertHingeProperty(m, null, {
      id: "HM2",
      direction: "M2",
      points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
      hysteresis: "kinematic",
    });

    // Relative property without yield -> refused naming property
    expect(() => setFrameHinges(m, ["F1"], [{ property: "HM3", at: 0 }])).toThrow(EditError);

    // Out-of-range at -> refused
    expect(() => setFrameHinges(m, ["F1"], [{ property: "HM3", at: 1.2, yield: { moment: 150 } }])).toThrow(EditError);

    // Two M3 hinges at same at -> refused
    expect(() =>
      setFrameHinges(m, ["F1"], [
        { property: "HM3", at: 0.5, yield: { moment: 150 } },
        { property: "HM3", at: 0.5, yield: { moment: 160 } },
      ]),
    ).toThrow(EditError);

    // Different directions at same at -> allowed; truss T1 and null N1 skipped
    const res = setFrameHinges(m, ["F1", "T1", "N1"], [
      { property: "HM3", at: 0, yield: { moment: 150 } },
      { property: "HM2", at: 0 },
    ]);
    expect(res.skipped).toEqual(["T1", "N1"]);
    expect(res.model.frames.find((f) => f.id === "F1")?.hinges).toHaveLength(2);
    expect(res.model.frames.find((f) => f.id === "T1")?.hinges).toBeUndefined();
    expect(res.model.frames.find((f) => f.id === "N1")?.hinges).toBeUndefined();

    // Hinge at released end in released direction -> refused
    const released = frameModel();
    released.hinge_properties = m.hinge_properties;
    released.frames[0].releases = { i: ["M3"] };
    expect(() => setFrameHinges(released, ["F1"], [{ property: "HM3", at: 0, yield: { moment: 150 } }])).toThrow(EditError);
    // M3 at end j (not released) is allowed
    expect(setFrameHinges(released, ["F1"], [{ property: "HM3", at: 1, yield: { moment: 150 } }]).model.frames[0].hinges).toHaveLength(1);
  });

  it("refuses setFrameHinges when a monitored hinge is removed or its property or at changes, but allows yield override change", () => {
    let m = frameModel();
    m = upsertHingeProperty(m, null, {
      id: "HM3",
      direction: "M3",
      relative: { moment: true },
      yield: { moment: 100 },
      points: defaultHingePoints(),
      hysteresis: "kinematic",
    });
    m = upsertHingeProperty(m, null, {
      id: "HM2",
      direction: "M2",
      points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
      hysteresis: "kinematic",
    });
    m = setFrameHinges(m, ["F1"], [
      { property: "HM3", at: 0, yield: { moment: 120 } },
      { property: "HM2", at: 1 },
    ]).model;
    m.monitors = [
      { id: "MH_ROT", frame: "F1", hinge: 0, measure: "plastic.R3" },
      { id: "MH_MOM", frame: "F1", hinge: 0, measure: "force.M3" },
    ];

    // Deleting the monitored hinge -> refused naming monitors and frame.
    let err: EditError | null = null;
    try {
      setFrameHinges(m, ["F1"], []);
    } catch (e) {
      err = e as EditError;
    }
    expect(err?.key).toBe("err.hingeMonitored");
    expect(err?.params).toEqual({ id: "F1", list: "MH_ROT, MH_MOM" });

    // Changing property at monitored index -> refused.
    expect(() => setFrameHinges(m, ["F1"], [{ property: "HM2", at: 0 }])).toThrow(EditError);

    // Changing at at monitored index -> refused.
    expect(() => setFrameHinges(m, ["F1"], [{ property: "HM3", at: 0.1 }])).toThrow(EditError);

    // Changing only yield override (and adding/removing unmonitored hinge at index 1) -> allowed.
    const ok = setFrameHinges(m, ["F1"], [{ property: "HM3", at: 0, yield: { moment: 180 } }]);
    expect(ok.model.frames.find((f) => f.id === "F1")?.hinges).toEqual([{ property: "HM3", at: 0, yield: { moment: 180 } }]);
  });

  it("refuses upsertHingeProperty edits that would break assigned frames (relative yield, released end, duplicate direction)", () => {
    let m = frameModel();
    m = upsertHingeProperty(m, null, {
      id: "H1",
      direction: "M3",
      points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
      hysteresis: "kinematic",
    });
    m = upsertHingeProperty(m, null, {
      id: "H2",
      direction: "M2",
      points: [[0, 80], [0.02, 90], [0.02, 15], [0.04, 15]],
      hysteresis: "kinematic",
    });
    m = setFrameHinges(m, ["F1"], [
      { property: "H1", at: 0 },
      { property: "H2", at: 0 },
    ]).model;

    // 1. Relative ticked when neither property nor frame row provides yield -> refused naming F1.
    let err: EditError | null = null;
    try {
      upsertHingeProperty(m, "H1", {
        id: "H1",
        direction: "M3",
        relative: { moment: true },
        points: defaultHingePoints(),
        hysteresis: "kinematic",
      });
    } catch (e) {
      err = e as EditError;
    }
    expect(err?.key).toBe("err.hingeNeedYield");
    expect(err?.params?.frame).toBe("F1");

    // 2. Direction change creating two M2 hinges at the same at on F1 -> refused naming F1.
    err = null;
    try {
      upsertHingeProperty(m, "H1", {
        id: "H1",
        direction: "M2",
        points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
        hysteresis: "kinematic",
      });
    } catch (e) {
      err = e as EditError;
    }
    expect(err?.key).toBe("err.hingeDuplicate");
    expect(err?.params).toEqual({ frame: "F1", dir: "M2", at: "0" });

    // 3. Direction change putting an assigned hinge at a released end -> refused naming F1.
    const rel = frameModel();
    rel.hinge_properties = m.hinge_properties;
    rel.frames[0].releases = { i: ["M2"], j: ["P"] };
    const withH1 = setFrameHinges(rel, ["F1"], [{ property: "H1", at: 0 }]).model;
    err = null;
    try {
      upsertHingeProperty(withH1, "H1", {
        id: "H1",
        direction: "M2",
        points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
        hysteresis: "kinematic",
      });
    } catch (e) {
      err = e as EditError;
    }
    expect(err?.key).toBe("err.hingeReleased");
    expect(err?.params).toEqual({ id: "F1", dir: "M2" });

    const withH1EndJ = setFrameHinges(rel, ["F1"], [{ property: "H1", at: 1 }]).model;
    err = null;
    try {
      upsertHingeProperty(withH1EndJ, "H1", {
        id: "H1",
        direction: "P",
        points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
        hysteresis: "kinematic",
      });
    } catch (e) {
      err = e as EditError;
    }
    expect(err?.key).toBe("err.hingeReleased");
    expect(err?.params).toEqual({ id: "F1", dir: "P" });
  });
});

describe("F4 isotropic hysteresis and F6 negative_limit", () => {
  it("accepts isotropic hysteresis on frame hinges and plastic links and preserves negative_limit", () => {
    let m = frameModel();
    m = upsertHingeProperty(m, null, {
      id: "H_ISO",
      direction: "M3",
      relative: { moment: true },
      yield: { moment: 150 },
      points: defaultHingePoints(),
      hysteresis: "isotropic",
      negative_limit: { ratio: 0.15, relative_length: 0.1 },
    });
    const hp = m.hinge_properties!.find((p) => p.id === "H_ISO")!;
    expect(hp.hysteresis).toBe("isotropic");
    expect(hp.negative_limit).toEqual({ ratio: 0.15, relative_length: 0.1 });

    // Ratio-only negative_limit on M2 is also valid.
    m = upsertHingeProperty(m, null, {
      id: "H_M2_NL",
      direction: "M2",
      points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]],
      hysteresis: "kinematic",
      negative_limit: { ratio: 0.2 },
    });
    expect(m.hinge_properties!.find((p) => p.id === "H_M2_NL")!.negative_limit).toEqual({ ratio: 0.2 });

    // Isotropic hysteresis on a plastic link law.
    m = upsertLinkProperty(m, null, {
      id: "LP_ISO",
      stiffness: { U2: 1000 },
      nonlinear: {
        U2: {
          law: "plastic",
          points: defaultPlasticPoints("U2"),
          hysteresis: "isotropic",
        },
      },
    });
    const lp = m.link_properties!.find((p) => p.id === "LP_ISO")!;
    expect(lp.nonlinear?.U2?.law).toBe("plastic");
    if (lp.nonlinear?.U2?.law === "plastic") expect(lp.nonlinear.U2.hysteresis).toBe("isotropic");
  });

  it("refuses negative_limit on non-moment hinges and out-of-range ratio or relative_length", () => {
    const m = frameModel();
    const base = {
      id: "H_BAD",
      points: [[0, 100], [0.02, 110], [0.02, 20], [0.04, 20]] as [number, number][],
      hysteresis: "kinematic" as const,
    };

    const catchKey = (fn: () => void) => {
      try {
        fn();
        return null;
      } catch (e) {
        return e instanceof EditError ? e.key : null;
      }
    };

    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "P", negative_limit: { ratio: 0.1 } }))).toBe("err.hingeNegLimitDir");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "V2", negative_limit: { ratio: 0.1 } }))).toBe("err.hingeNegLimitDir");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "T", negative_limit: { ratio: 0.1 } }))).toBe("err.hingeNegLimitDir");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "M3", negative_limit: { ratio: 0 } }))).toBe("err.hingeNegLimitRatio");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "M3", negative_limit: { ratio: -0.1 } }))).toBe("err.hingeNegLimitRatio");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "M3", negative_limit: { ratio: 0.1, relative_length: 0 } }))).toBe("err.hingeNegLimitRelLen");
    expect(catchKey(() => upsertHingeProperty(m, null, { ...base, direction: "M3", negative_limit: { ratio: 0.1, relative_length: 1.05 } }))).toBe("err.hingeNegLimitRelLen");
  });
});

