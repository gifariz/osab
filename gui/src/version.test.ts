import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { en } from "./i18n/en";
import { id } from "./i18n/id";
import { VERSION } from "./version";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

describe("the app's version", () => {
  it("is the same number in package.json, tauri.conf.json and the workspace Cargo.toml", () => {
    expect(VERSION).toMatch(/^\d+\.\d+\.\d+(-[ab]\d+)?$/);
    expect(JSON.parse(read("../src-tauri/tauri.conf.json")).version).toBe(VERSION);
    expect(read("../../Cargo.toml")).toMatch(new RegExp(`\\[workspace\\.package\\]\\s*\\nversion = "${VERSION.replace(/\./g, "\\.")}"`));
  });

  it("stands in About OSAB beside the kinds of analysis there are, nonlinear and time history too", () => {
    expect(en["md2.aboutLine1"]).toMatch(/nonlinear.*time history/);
    expect(id["md2.aboutLine1"]).toMatch(/nonlinier.*riwayat waktu/);
  });

  it("is shown in About OSAB (never a number written into the text)", () => {
    for (const lang of [en, id]) {
      expect(lang["md2.aboutLine1"]).toContain("{version}");
      expect(lang["md2.aboutLine1"]).not.toMatch(/\b\d+\.\d+\b/);
    }
  });
});
