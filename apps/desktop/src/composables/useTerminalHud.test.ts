import { describe, expect, it } from "vitest";
import { hudVisible, type HudTerminal } from "./useTerminalHud.js";

const terminal = (overrides: Partial<HudTerminal>): HudTerminal => ({ id: "t1", kind: "claude", title: "Claude", projectId: null, running: true, exitCode: null, ...overrides });

describe("hudVisible", () => {
  it("shows running agents and hides plain shells and dismissed ones", () => {
    expect(hudVisible(terminal({}), {}, new Set(), 0)).toBe(true);
    expect(hudVisible(terminal({ kind: "shell" }), {}, new Set(), 0)).toBe(false);
    expect(hudVisible(terminal({}), {}, new Set(["t1"]), 0)).toBe(false);
  });

  it("keeps a finished agent for a short while, then drops it", () => {
    const done = terminal({ running: false, exitCode: 0 });
    expect(hudVisible(done, { t1: 1_000 }, new Set(), 30_000)).toBe(true);
    expect(hudVisible(done, { t1: 1_000 }, new Set(), 200_000)).toBe(false);
    expect(hudVisible(done, {}, new Set(), 0)).toBe(false);
  });
});
