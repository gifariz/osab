// PIECE 4: converter warnings rendered first in ImportReportDialog / ReportView,
// and new nonlinear static cases default to events: "off" in models with fiber walls (existing cases unchanged).

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";

import { setLang, t } from "../i18n";
import type { ConvertReport } from "../ipc/backend";
import type { LoadCase, Model } from "../model/types";
import { ReportView, warningLine } from "../ui/dialogs/ConvertDialogs";
import { hasFiberWalls, initialNonlinearEvents } from "../ui/dialogs/LoadPatternDialogs";

afterEach(() => {
  setLang("en");
});

describe("converter warnings in report view", () => {
  const sampleReport: ConvertReport = {
    source: { format: "text", program: "Model", version: "1.0", units: ["kN", "m"] },
    warnings: [
      { rule: "w.first", what: "wall fiber mesh coarse", effect: "check fiber count before running", count: 2 },
      { rule: "w.second", what: "hinge backbone truncated", effect: "review last point", count: 1 },
    ],
    unknown: [
      { line: 42, what: "unknown card", section: "LOAD", keyword: "X", key: "K", value: "1", effect: "ignored", count: 1 },
    ],
    not_converted: [
      { rule: "nc.one", what: "staged construction", effect: "case left out", count: 1 },
    ],
  };

  it("formats warning lines without exposing internal rule keys", () => {
    const line = warningLine(sampleReport.warnings![0]);
    expect(line).toBe("wall fiber mesh coarse (2×) - Effect: check fiber count before running");
    expect(line).not.toContain("w.first");
  });

  it("renders warnings first, before unknown and not_converted rows, in both en and id", () => {
    const html = renderToStaticMarkup(createElement(ReportView, { report: sampleReport, source: true }));
    const warnIdx = html.indexOf("<h4>Warnings</h4>");
    const unkIdx = html.indexOf("<h4>Unknown (left out)</h4>");
    const ncIdx = html.indexOf("<h4>Not converted</h4>");
    expect(warnIdx).toBeGreaterThan(-1);
    expect(unkIdx).toBeGreaterThan(warnIdx);
    expect(ncIdx).toBeGreaterThan(unkIdx);
    expect(html).toContain("wall fiber mesh coarse (2×)");
    expect(html).toContain("hinge backbone truncated (1×)");
    expect(html).not.toContain(t("rp.clean"));

    setLang("id");
    const idHtml = renderToStaticMarkup(createElement(ReportView, { report: sampleReport, source: true }));
    const idWarnIdx = idHtml.indexOf("<h4>Peringatan</h4>");
    const idUnkIdx = idHtml.indexOf("<h4>Tidak dikenal (dilewati)</h4>");
    expect(idWarnIdx).toBeGreaterThan(-1);
    expect(idUnkIdx).toBeGreaterThan(idWarnIdx);
  });
});

describe("C1: events off default for new nonlinear static cases in fiber-wall models", () => {
  const fiberSectionModel = {
    area_sections: [
      {
        id: "W250",
        type: "shell-thin" as const,
        thickness: 0.25,
        material: "C30",
        wall_reinforcement: { vertical: 0.01, concrete: "C30", steel: "R400" },
      },
    ],
    areas: [{ id: "W1", nodes: ["1", "2", "3", "4"], section: "W250" }],
  } as unknown as Pick<Model, "area_sections" | "areas">;

  const plainModel = {
    area_sections: [{ id: "S200", type: "shell-thin" as const, thickness: 0.2, material: "C30" }],
    areas: [],
  } as unknown as Pick<Model, "area_sections" | "areas">;

  it("detects fiber walls on area_sections or areas", () => {
    expect(hasFiberWalls(fiberSectionModel)).toBe(true);
    expect(hasFiberWalls(plainModel)).toBe(false);
    expect(
      hasFiberWalls({
        area_sections: [],
        areas: [{ id: "W1", nodes: ["1", "2", "3", "4"], section: "S200", wall_reinforcement: { vertical: 0.01, concrete: "C30", steel: "R400" } }],
      } as unknown as Pick<Model, "area_sections" | "areas">),
    ).toBe(true);
  });

  it("defaults new nonlinear static cases to events: off in fiber-wall models while keeping existing cases unchanged", () => {
    expect(initialNonlinearEvents(fiberSectionModel, undefined)).toBe("off");
    expect(initialNonlinearEvents(plainModel, undefined)).toBe("");

    const existingDefault: LoadCase = { id: "GRAV", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} };
    const existingOn: LoadCase = { id: "PUSH", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: { events: "on" } };
    expect(initialNonlinearEvents(fiberSectionModel, existingDefault)).toBe("");
    expect(initialNonlinearEvents(fiberSectionModel, existingOn)).toBe("on");
  });
});
