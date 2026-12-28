// The Windows version of the release this build belongs to, for the web version's download window: the build works it
// out from the version (scripts/release.mjs, vite.config.ts), with the files' sizes when it has the finished files.

import type { Release } from "../scripts/release.mjs";

declare const __OSAB_RELEASE__: Release;

export const RELEASE: Release = __OSAB_RELEASE__;

/** A file's size in whole megabytes, as download pages show it. */
export const megabytes = (bytes: number): number => Math.round(bytes / 1e6);
