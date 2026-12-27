import { describe, expect, it } from "vitest";
import type { LumardEvent } from "@lumard/contracts";
import { levelHistorySize, parseEarCaption, parseEarFollowUp, parseEarLevel, parseEarPanel, parseEarState, pushLevel } from "./useEarState.js";

function event(type: LumardEvent["type"], payload: Record<string, unknown>): LumardEvent {
  return { eventId: "e1", timestamp: "2026-10-06T12:00:00Z", type, payload };
}

describe("parseEarState", () => {
  it("reads lumard-ear's voice.state", () => {
    expect(parseEarState(event("voice.state", { state: "listening" }))).toBe("listening");
  });

  it("reads the caption lumard-ear attaches", () => {
    expect(parseEarCaption(event("voice.state", { state: "thinking", caption: " Você: toca aí " }))).toBe("Você: toca aí");
    expect(parseEarCaption(event("voice.state", { state: "idle", caption: null }))).toBeNull();
  });

  it("distinguishes the hands-free follow-up window", () => {
    expect(parseEarFollowUp(event("voice.state", { state: "listening", followUp: true }))).toBe(true);
    expect(parseEarFollowUp(event("voice.state", { state: "listening" }))).toBe(false);
    expect(parseEarFollowUp(event("voice.state", { state: "idle", followUp: true }))).toBe(false);
  });

  it("ignores other events and unknown states", () => {
    expect(parseEarState(event("system.notification", { state: "listening" }))).toBeNull();
    expect(parseEarState(event("voice.state", { state: "dancing" }))).toBeNull();
  });
});

describe("mic level", () => {
  it("reads and clamps lumard-ear's voice.level", () => {
    expect(parseEarLevel(event("voice.level", { level: 0.4 }))).toBe(0.4);
    expect(parseEarLevel(event("voice.level", { level: 3 }))).toBe(1);
    expect(parseEarLevel(event("voice.level", { level: "alto" }))).toBeNull();
    expect(parseEarLevel(event("voice.state", { level: 0.4 }))).toBeNull();
  });

  it("keeps only the latest readings", () => {
    let history: number[] = [];
    for (let index = 0; index < levelHistorySize + 10; index += 1) history = pushLevel(history, index / 100);
    expect(history).toHaveLength(levelHistorySize);
    expect(history.at(-1)).toBeCloseTo((levelHistorySize + 9) / 100);
  });
});

describe("parseEarPanel", () => {
  it("reads a well-formed voice.panel", () => {
    const payload = { title: "Painel", items: [{ label: "CPU", value: "12%" }] };
    expect(parseEarPanel(event("voice.panel", payload))).toEqual(payload);
  });

  it("rejects malformed panels and other event types", () => {
    expect(parseEarPanel(event("voice.panel", { title: "Painel", items: [] }))).toBeNull();
    expect(parseEarPanel(event("voice.panel", { title: "", items: [{ label: "a", value: "b" }] }))).toBeNull();
    expect(parseEarPanel(event("voice.state", { title: "Painel", items: [{ label: "a", value: "b" }] }))).toBeNull();
  });
});
