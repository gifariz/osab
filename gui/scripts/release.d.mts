// Types of release.mjs (the release a build belongs to), for vite.config.ts, the app and the unit tests.
export interface ReleaseFile {
  name: string;
  url: string;
  /** Null when the build does not know the finished files. */
  bytes: number | null;
}
export interface Release {
  version: string;
  page: string;
  portable: ReleaseFile;
  installer: ReleaseFile;
}
export const REPOSITORY: string;
export function releaseOf(version: string, folder?: string): Release;
