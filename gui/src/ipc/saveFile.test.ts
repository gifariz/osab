// The desktop app's save of an exported file returns its whole path, so "Written to ..." says which folder
// (walk-through item 12, 2026-11-29: it gave the name only).

import { describe, expect, it, vi } from "vitest";

const target = "C:\Jobs\Tower\export.f2k";
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn(async () => target), open: vi.fn(), ask: vi.fn() }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

const { backend } = await import("./backend");
const { t } = await import("../i18n");

describe("saving an export in the desktop app", () => {
  it("returns the whole path, and the notice names the folder", async () => {
    expect(backend.kind).toBe("desktop");
    const saved = await backend.saveFile("export.f2k", new Uint8Array([1, 2]), { name: "SAFE text model (.f2k)", extensions: ["f2k"] });
    expect(saved).toBe(target);
    expect(t("msg.exported", { path: saved! })).toBe("Written to C:\Jobs\Tower\export.f2k.");
  });
});
