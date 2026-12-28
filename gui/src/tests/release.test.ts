// The release a build belongs to (gui/scripts/release.mjs): the names and links of the Windows files made from the
// version, and their sizes from the finished files.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { afterAll, describe, expect, it } from "vitest";

import { releaseOf } from "../../scripts/release.mjs";
import { RELEASE, megabytes } from "../release";
import { VERSION } from "../version";

const gui = fileURLToPath(new URL("../../", import.meta.url));
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "osab-release-"));
afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));

describe("the release of this version", () => {
  it("has the Windows files under their names, in the release of exactly this version", () => {
    const tauri = JSON.parse(fs.readFileSync(path.join(gui, "src-tauri", "tauri.conf.json"), "utf8"));
    const files = "https://github.com/gifariz/osab/releases/download";
    // The installer's name as the desktop build makes it: product, version, kind of processor.
    const installer = `${tauri.productName}_${tauri.version}_x64-setup.exe`;
    expect(RELEASE).toMatchObject({
      version: VERSION,
      page: `https://github.com/gifariz/osab/releases/tag/v${VERSION}`,
      portable: { name: "OSAB-portable.exe", url: `${files}/v${VERSION}/OSAB-portable.exe` },
      installer: { name: installer, url: `${files}/v${VERSION}/${installer}` },
    });
  });

  it("knows the sizes only from the finished files, and refuses a folder without one of them", () => {
    expect([releaseOf("9.8.7").portable.bytes, releaseOf("9.8.7").installer.bytes]).toEqual([null, null]);
    fs.writeFileSync(path.join(tmp, "OSAB-portable.exe"), "x".repeat(1500));
    expect(() => releaseOf("9.8.7", tmp)).toThrow(/OSAB_9\.8\.7_x64-setup\.exe is missing/);
    fs.writeFileSync(path.join(tmp, "OSAB_9.8.7_x64-setup.exe"), "x".repeat(700));
    expect([releaseOf("9.8.7", tmp).portable.bytes, releaseOf("9.8.7", tmp).installer.bytes]).toEqual([1500, 700]);
    expect([megabytes(49_711_104), megabytes(17_125_581)]).toEqual([50, 17]);
  });
});

