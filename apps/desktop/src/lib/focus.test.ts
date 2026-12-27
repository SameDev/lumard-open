import { describe, expect, it } from "vitest";
import type { FocusSession } from "@lumard/contracts";
import { formatCountdown, isActiveState, needsResult, secondsLeft } from "./focus.js";

function session(overrides: Partial<FocusSession> = {}): FocusSession {
  return {
    id: "1", goal: "x", projectId: null, preset: "deep", focusMinutes: 50, shortBreakMinutes: 10, longBreakMinutes: 30,
    cyclesTotal: 3, cycle: 1, state: "focusing", resumeState: null, phaseEndsAt: "2026-10-15T22:50:00.000Z", remainingSecs: null,
    deadlineAt: null, deadlineWarnedAt: null, startedAt: "2026-10-15T22:00:00.000Z", endedAt: null, outcome: null, note: null, nextStep: null,
    createdAt: "", updatedAt: "", remainingInPhaseSecs: null, deadlineLocal: null, ...overrides
  };
}

describe("focus helpers", () => {
  it("counts down from the server timestamp and never goes negative", () => {
    const start = new Date("2026-10-15T22:00:00.000Z").getTime();
    expect(secondsLeft(session(), start)).toBe(3000);
    expect(secondsLeft(session(), start + 3_000_000 + 5_000)).toBe(0);
  });

  it("freezes while paused and has no countdown once finished", () => {
    expect(secondsLeft(session({ state: "paused", phaseEndsAt: null, remainingSecs: 600 }), Date.now())).toBe(600);
    expect(secondsLeft(session({ state: "ended", phaseEndsAt: null }), Date.now())).toBeNull();
  });

  it("formats minutes and hours", () => {
    expect(formatCountdown(65)).toBe("01:05");
    expect(formatCountdown(3725)).toBe("1:02:05");
    expect(formatCountdown(-3)).toBe("00:00");
  });

  it("asks for a result only after the session ended without one", () => {
    expect(needsResult(session({ state: "ended" }))).toBe(true);
    expect(needsResult(session({ state: "expired", outcome: "partial" }))).toBe(false);
    expect(needsResult(session({ state: "cancelled" }))).toBe(false);
    expect(isActiveState("paused")).toBe(true);
    expect(isActiveState("ended")).toBe(false);
  });
});
