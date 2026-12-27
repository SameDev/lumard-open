import { describe, expect, it } from "vitest";
import type { LumardEvent } from "@lumard/contracts";
import { gazeToward, reactionForEvent, resolveMood, sleepAfterMs } from "./ena.js";
import { maskPose } from "./voiceStage.js";

const event = (type: LumardEvent["type"], payload: Record<string, unknown> = {}): LumardEvent => ({ eventId: "e", timestamp: "t", type, payload });

describe("reactionForEvent", () => {
  it("turns failures into an error with the tool name", () => {
    const reaction = reactionForEvent(event("tool.failed", { tool: "git.push" }));
    expect(reaction?.mood).toBe("error");
    expect(reaction?.bubble).toContain("git.push");
  });

  it("tells a clean agent exit from a failed one", () => {
    expect(reactionForEvent(event("terminal.agent_finished", { exitCode: 0 }))?.mood).toBe("happy");
    expect(reactionForEvent(event("terminal.agent_finished", { exitCode: 2 }))?.mood).toBe("error");
  });

  it("alerts instead of reporting failure when an agent only went quiet", () => {
    expect(reactionForEvent(event("terminal.agent_finished", { reason: "idle", exitCode: null }))?.mood).toBe("alert");
  });

  it("asks for attention when an agent shows an approval prompt", () => {
    const reaction = reactionForEvent(event("terminal.agent_needs_input", { title: "Claude Code" }));
    expect(reaction?.mood).toBe("alert");
    expect(reaction?.bubble).toContain("Claude Code");
  });

  it("tells passing checks from failing ones", () => {
    expect(reactionForEvent(event("agent_run.checks_finished", { passed: 3, total: 3 }))?.mood).toBe("happy");
    expect(reactionForEvent(event("agent_run.checks_finished", { passed: 2, total: 3 }))?.mood).toBe("alert");
  });

  it("ignores events with no personality", () => {
    expect(reactionForEvent(event("voice.level", { level: 0.4 }))).toBeNull();
    expect(reactionForEvent(event("assistant.token"))).toBeNull();
  });
});

describe("resolveMood", () => {
  it("never overrides offline or muted", () => {
    const reaction = { mood: "happy" as const, holdMs: 1000 };
    expect(resolveMood("offline", reaction, 0)).toBe("offline");
    expect(resolveMood("muted", reaction, 0)).toBe("muted");
  });

  it("lets a reaction win over the base stage", () => {
    expect(resolveMood("idle", { mood: "alert", holdMs: 1000 }, 0)).toBe("alert");
  });

  it("falls asleep only when idle for long enough", () => {
    expect(resolveMood("idle", null, sleepAfterMs)).toBe("sleeping");
    expect(resolveMood("idle", null, sleepAfterMs - 1)).toBe("idle");
    expect(resolveMood("thinking", null, sleepAfterMs * 2)).toBe("thinking");
  });
});

describe("gazeToward", () => {
  const box = { left: 0, top: 0, width: 100, height: 100 };

  it("looks at the pointer direction", () => {
    expect(gazeToward({ x: 500, y: 50 }, box).x).toBeGreaterThan(0.9);
    expect(gazeToward({ x: -400, y: 50 }, box).x).toBeLessThan(-0.9);
  });

  it("stays centered when the pointer is on the mask", () => {
    expect(gazeToward({ x: 50, y: 50 }, box)).toEqual({ x: 0, y: 0 });
  });
});

describe("maskPose moods", () => {
  it("colors state by tint", () => {
    expect(maskPose("error", 0).tint).toBe("danger");
    expect(maskPose("happy", 0).tint).toBe("ok");
    expect(maskPose("alert", 0).tint).toBe("warn");
  });

  it("closes the eyes asleep", () => {
    expect(maskPose("sleeping", 0).eye).toBeLessThan(0.1);
  });
});
