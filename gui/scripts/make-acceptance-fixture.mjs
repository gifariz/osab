// Regenerates gui/src/ui/tables/__fixtures__/acceptance.json and acceptance-force.json from their model files using osab-cli.
// Run from repo root or gui/:
//   node gui/scripts/make-acceptance-fixture.mjs
// Requires `cargo build -p osab-cli` (or an existing target/debug/osab[.exe]).

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(fileURLToPath(new URL("../../", import.meta.url)));
const fixturesDir = join(repo, "gui", "src", "ui", "tables", "__fixtures__");
const targetDir = process.env.CARGO_TARGET_DIR || join(repo, "target");
const bin = join(targetDir, "debug", process.platform === "win32" ? "osab.exe" : "osab");

const pairs = [
  ["acceptance-model.json", "acceptance.json"],
  ["acceptance-force-model.json", "acceptance-force.json"],
];

for (const [modelFile, outFile] of pairs) {
  const modelPath = join(fixturesDir, modelFile);
  const outPath = join(fixturesDir, outFile);
  const tmp = mkdtempSync(join(tmpdir(), "osab-acc-fixture-"));
  try {
    const resDir = join(tmp, "out.results");
    execFileSync(bin, ["solve", modelPath, "-o", resDir], { stdio: "inherit" });
    execFileSync(bin, ["results", resDir, "acceptance"], { stdio: "inherit" });
    copyFileSync(join(resDir, "acceptance.json"), outPath);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}
