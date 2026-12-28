// The download button for the Windows app: in the web version at the end of the menu bar and in its welcome, in both
// languages, with the links of this version's release; the desktop app shows none.

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => vi.resetModules());

/** The app's parts in the desktop app or in a browser, in one language. */
async function parts(desktop: boolean, lang: "en" | "id") {
  vi.doMock("@tauri-apps/api/core", () => ({ isTauri: () => desktop, invoke: vi.fn(async () => undefined) }));
  const { usePrefs } = await import("../state/prefs");
  usePrefs.getState().set({ lang });
  const { MenuBar } = await import("./MenuBar");
  const { WelcomeDialog, DownloadDialog } = await import("./dialogs/DemoDialogs");
  const { RELEASE } = await import("../release");
  const html = (c: () => unknown) => renderToStaticMarkup(createElement(c as () => null));
  return { bar: html(MenuBar), welcome: html(WelcomeDialog), window: html(DownloadDialog), RELEASE };
}

describe("the download button", () => {
  it.each([
    ["en", "Download for Windows", "for Windows, free"],
    ["id", "Unduh untuk Windows", "untuk Windows, gratis"],
  ] as const)("web version, %s: in the menu bar and the welcome, the window linking this version's files", async (lang, label, title) => {
    const { bar, welcome, window, RELEASE } = await parts(false, lang);
    expect(bar.split(`aria-label="${label}"`)).toHaveLength(2);
    expect(welcome.split(`aria-label="${label}"`)).toHaveLength(2);
    expect(window).toContain(`OSAB ${RELEASE.version} ${title}`);
    const links = [...window.matchAll(/<a [^>]*>/g)].map((m) => m[0]);
    expect(links.map((l) => l.match(/href="([^"]+)"/)![1])).toEqual([RELEASE.portable.url, RELEASE.installer.url, RELEASE.page]);
    // Each opens beside the app, so the model stays open.
    for (const l of links) expect(l).toContain('target="_blank" rel="noopener"');
    // This build does not know the finished files: no size rather than a wrong one.
    if (RELEASE.portable.bytes === null) expect(window).not.toContain(" MB");
  }, 60_000);

  it("desktop app: none", async () => {
    const { bar, welcome } = await parts(true, "en");
    expect(bar).toContain("menu-title");
    expect(bar + welcome).not.toContain("Download for Windows");
  }, 60_000);
});
