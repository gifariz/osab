// The release this build belongs to, in one place: the version comes from package.json, and the release page, the
// Windows files' names and their links are made from it, for the web version's download window (src/release.ts).

import fs from "node:fs";
import path from "node:path";

export const REPOSITORY = "https://github.com/gifariz/osab";

/**
 * The release of `version`: its page and the Windows files, with their sizes in bytes when `folder` (the finished
 * files) is given, else null. A file missing from a named folder is an error: its link would lead nowhere.
 */
export function releaseOf(version, folder) {
  const file = (name) => {
    const at = folder ? path.join(folder, name) : null;
    if (at && !fs.existsSync(at)) throw new Error(`release files: ${at} is missing`);
    return { name, url: `${REPOSITORY}/releases/download/v${version}/${name}`, bytes: at ? fs.statSync(at).size : null };
  };
  return { version, page: `${REPOSITORY}/releases/tag/v${version}`, portable: file("OSAB-portable.exe"), installer: file(`OSAB_${version}_x64-setup.exe`) };
}
