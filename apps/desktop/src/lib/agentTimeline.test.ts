import { describe, expect, it } from "vitest";
import type { AgentHistoryTurn, AgentSession } from "@lumard/contracts";
import { buildTimeline } from "./agentTimeline.js";
import { buildMission } from "./mission.js";

const at = (hour: number, minute = 0) => new Date(2026, 11, 29, hour, minute).getTime();
const iso = (hour: number, minute = 0) => new Date(at(hour, minute)).toISOString();
const now = at(14, 30);

const turn = (overrides: Partial<AgentHistoryTurn> = {}): AgentHistoryTurn => ({
  agent: "claude", project: "Loja", branch: "main", task: "corrige o CI", startedAt: iso(9), endedAt: iso(10),
  compared: true, commits: [], commitCount: 0, files: 1, checks: [], ...overrides
});
const session = (overrides: Partial<AgentSession> = {}): AgentSession => ({
  pid: 42, agent: "claude", project: "Loja", cwd: "/p/loja", branch: "main", changedFiles: 0, state: "working",
  since: iso(14), startedAt: iso(9), task: null, question: null, permission: null, conflict: null, pull: null, ...overrides
});
const items = (...sessions: AgentSession[]) => {
  const mission = buildMission([], sessions, [], now);
  return [...mission.needsYou, ...mission.working, ...mission.done, ...mission.open];
};

describe("buildTimeline", () => {
  it("joins the day's history and the live stretch of the same agent in one row", () => {
    const { rows } = buildTimeline(items(session()), [turn()], now);
    expect(rows).toHaveLength(1);
    expect(rows[0]?.label).toBe("Executando");
    expect(rows[0]?.segments.map((segment) => segment.state)).toEqual(["done", "running"]);
  });

  it("puts who waits for you first and marks a failed check", () => {
    const { rows } = buildTimeline(items(session({ project: "Horta", state: "needs_you" }), session({ pid: 7, project: "Site" })), [turn({ checks: [{ command: "pnpm test", passed: false }] })], now);
    expect(rows.map((row) => row.project)).toEqual(["Horta", "Site", "Loja"]);
    expect(rows[2]?.segments[0]?.state).toBe("failed");
  });

  it("draws no stretch for a session that is only open", () => {
    expect(buildTimeline(items(session({ state: "open" })), [], now).rows[0]?.segments).toEqual([]);
  });

  it("keeps every mark inside the axis, also right after midnight", () => {
    const early = at(0, 5);
    const { rows, hours, now: marker } = buildTimeline(items(session({ since: new Date(at(0) - 3_600_000).toISOString() })), [], early);
    const segment = rows[0]?.segments[0];
    expect(segment?.left).toBe(0);
    expect((segment?.left ?? 0) + (segment?.width ?? 0)).toBeLessThanOrEqual(100);
    expect(marker).toBeLessThanOrEqual(100);
    expect(hours[0]?.label).toBe("00:00");
  });
});
