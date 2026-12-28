// Builds the release WebAssembly solver and copies it to src/ipc/osab.wasm for the browser worker
// and tests. The web release remaps machine paths. Local builds share the plain build cache.

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(fileURLToPath(new URL("../../", import.meta.url)));
const triple = "wasm32-unknown-unknown";
const separator = "\x1f";

function cargo(args, options = {}) {
  const run = spawnSync("cargo", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], ...options });
  if (run.error) throw run.error;
  if (run.status !== 0) throw new Error(`cargo ${args[0]} failed (${run.status ?? run.signal})`);
  return run.stdout;
}

function configuredFlags(targetDir) {
  // A build script receives the effective target flags, including matching config sections.
  mkdirSync(targetDir, { recursive: true });
  const probe = mkdtempSync(join(realpathSync.native(targetDir), "wasm-flags-"));
  try {
    const manifest = join(probe, "Cargo.toml");
    writeFileSync(manifest, '[workspace]\n[package]\nname = "wasm-flags"\nversion = "0.0.0"\n[lib]\npath = "lib.rs"\n');
    writeFileSync(join(probe, "lib.rs"), "#![no_std]\n");
    writeFileSync(join(probe, "build.rs"), `fn main() {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        std::fs::write(out.join("flags"), std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap()).unwrap();
    }`);
    const out = join(probe, "out");
    const messages = cargo(["check", "-q", "--release", "--target", triple, "--manifest-path", manifest,
      "--target-dir", out, "--config", `build.build-dir=${JSON.stringify(out)}`, "--message-format=json-render-diagnostics"]);
    const script = messages.trim().split("\n").map(line => JSON.parse(line))
      .find(message => message.reason === "build-script-executed");
    return readFileSync(join(script.out_dir, "flags"), "utf8");
  } finally {
    rmSync(probe, { recursive: true, force: true });
  }
}

function remapFlags(targetDir, buildDir) {
  const home = homedir();
  const cargoHome = resolve(repo, process.env.CARGO_HOME || join(home, ".cargo"));
  const rustupHome = resolve(repo, process.env.RUSTUP_HOME || join(home, ".rustup"));
  const mappings = new Map();
  for (const [from, to] of [[home, "home"], [repo, "osab"], [targetDir, "target"], [buildDir, "target"],
    [cargoHome, "cargo"], [rustupHome, "rustup"], [join(cargoHome, "registry"), "cargo"]]) {
    if (!from) continue;
    // Include resolved junctions and both path spellings on Windows.
    for (const path of [from, existsSync(from) ? realpathSync.native(from) : from]) {
      mappings.set(path, to);
      if (process.platform === "win32") mappings.set(path.replaceAll("\\", "/"), to);
    }
  }
  // The last matching prefix wins, so more specific paths go last.
  return [...mappings].sort(([a], [b]) => a.length - b.length)
    .map(([from, to]) => `--remap-path-prefix=${from}=${to}`);
}

const { target_directory: targetDir, build_directory: buildDir } = JSON.parse(cargo(["metadata", "--format-version", "1", "--no-deps"]));
const env = { ...process.env };
if (process.argv.includes("--remap-paths")) {
  const flags = configuredFlags(targetDir);
  env.CARGO_ENCODED_RUSTFLAGS = [flags, ...remapFlags(targetDir, buildDir)].filter(Boolean).join(separator);
}
try {
  cargo(["build", "-q", "--release", "--target", triple, "-p", "osab-web"], { env, stdio: "inherit" });
} catch (error) {
  console.error(`build-wasm: ${error.message}. If the target is missing: rustup target add ${triple}`);
  process.exit(1);
}
copyFileSync(join(targetDir, triple, "release", "osab_web.wasm"), fileURLToPath(new URL("../src/ipc/osab.wasm", import.meta.url)));
