// The command-line solver that specs compare the app with: the newest build of this checkout.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

/** The newest osab executable in CARGO_TARGET_DIR and this checkout's `target`, debug or release,
 *  and a line for failure messages that says which one it is and when it was built. */
export function findOsabCli(): { bin: string; about: string } {
  const exe = process.platform === "win32" ? "osab.exe" : "osab";
  const roots = [process.env.CARGO_TARGET_DIR, path.join(REPO_ROOT, "target")].filter((x): x is string => !!x);
  const found = roots
    .flatMap((r) => ["release", "debug"].map((profile) => path.resolve(r, profile, exe)))
    .filter((p) => fs.existsSync(p))
    .map((bin) => ({ bin, built: fs.statSync(bin).mtime }))
    .sort((a, b) => b.built.getTime() - a.built.getTime());
  if (found.length === 0) throw new Error(`osab CLI binary not found in ${roots.join(", ")}`);
  const { bin, built } = found[0];
  return { bin, about: `compared with ${bin}, built ${built.toISOString()}` };
}
