// The app's version as package.json states it; the release commit sets the same number in the workspace
// Cargo.toml and in tauri.conf.json (version.test.ts checks that the three agree).
import pkg from "../package.json";

export const VERSION: string = pkg.version;
