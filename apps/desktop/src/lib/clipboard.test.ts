import { describe, expect, it, vi } from "vitest";
import { imageFromClipboardData, pasteHasText, readClipboardImage, terminalClipboardKeyHandler } from "./clipboard.js";

const png = new File(["x"], "a.png", { type: "image/png" });

describe("imageFromClipboardData", () => {
  it("reads an image item", () => {
    expect(imageFromClipboardData({ items: [{ kind: "string", type: "text/plain", getAsFile: () => null }, { kind: "file", type: "image/png", getAsFile: () => png }] })).toBe(png);
  });

  it("falls back to files when items expose no image", () => {
    expect(imageFromClipboardData({ items: [{ kind: "file", type: "image/png", getAsFile: () => null }], files: [png] })).toBe(png);
    expect(imageFromClipboardData({ files: [png] })).toBe(png);
  });

  it("ignores text-only and empty clipboards", () => {
    expect(imageFromClipboardData({ items: [{ kind: "string", type: "text/plain", getAsFile: () => null }] })).toBeNull();
    expect(imageFromClipboardData(null)).toBeNull();
  });
});

describe("readClipboardImage", () => {
  it("reads the image through the async clipboard API", async () => {
    const file = await readClipboardImage(async () => [{ types: ["text/plain", "image/png"], getType: async () => new Blob(["x"], { type: "image/png" }) }]);
    expect(file?.type).toBe("image/png");
    expect(file?.name).toMatch(/\.png$/);
  });

  it("returns null when denied or without image", async () => {
    expect(await readClipboardImage(async () => { throw new Error("denied"); })).toBeNull();
    expect(await readClipboardImage(async () => [{ types: ["text/plain"], getType: async () => new Blob() }])).toBeNull();
  });
});

describe("pasteHasText", () => {
  it("detects text payloads", () => {
    expect(pasteHasText({ getData: (format) => (format === "text/plain" ? "oi" : "") })).toBe(true);
    expect(pasteHasText({ getData: () => "" })).toBe(false);
  });
});

describe("terminalClipboardKeyHandler", () => {
  const key = (init: Partial<KeyboardEvent>) => ({ type: "keydown", ctrlKey: true, shiftKey: true, altKey: false, metaKey: false, key: "C", preventDefault: vi.fn(), ...init }) as unknown as KeyboardEvent;

  it("copies the selection on Ctrl+Shift+C", () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    const handler = terminalClipboardKeyHandler({ getSelection: () => "abc", paste: vi.fn() }, { writeText, readText: vi.fn() });
    expect(handler(key({}))).toBe(false);
    expect(writeText).toHaveBeenCalledWith("abc");
  });

  it("pastes clipboard text on Ctrl+Shift+V", async () => {
    const paste = vi.fn();
    const handler = terminalClipboardKeyHandler({ getSelection: () => "", paste }, { writeText: vi.fn(), readText: vi.fn().mockResolvedValue("ls") });
    expect(handler(key({ key: "V" }))).toBe(false);
    await Promise.resolve(); await Promise.resolve();
    expect(paste).toHaveBeenCalledWith("ls");
  });

  it("leaves plain Ctrl+C and other keys to the terminal", () => {
    const handler = terminalClipboardKeyHandler({ getSelection: () => "abc", paste: vi.fn() }, { writeText: vi.fn(), readText: vi.fn() });
    expect(handler(key({ shiftKey: false }))).toBe(true);
    expect(handler(key({ key: "a" }))).toBe(true);
  });
});
