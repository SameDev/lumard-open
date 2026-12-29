import { describe, expect, it } from "vitest";
import type { AgentHistoryTurn } from "@lumard/contracts";
import { dayMarkdown, daySummary, shiftDay, turnResult } from "./agentHistory.js";

const turn = (overrides: Partial<AgentHistoryTurn> = {}): AgentHistoryTurn => ({
  agent: "claude", project: "Horta", branch: "main", task: "corrige o CI", startedAt: "2026-12-28T12:00:00Z", endedAt: "2026-12-28T12:10:00Z",
  compared: true, commits: ["a1 Corrige"], commitCount: 1, files: 2, checks: [{ command: "npm test", passed: true }], ...overrides
});

describe("agent history", () => {
  it("says what came out of a request and never invents a result", () => {
    expect(turnResult(turn())).toContain("1 commit · 2 arquivos alterados · passou: npm test");
    expect(turnResult(turn({ checks: [{ command: "npm test", passed: true }, { command: "npm run lint", passed: false }] }))).toContain("falhou: npm run lint");
    expect(turnResult(turn({ checks: [{ command: "npm test", passed: null }] }))).not.toContain("passou");
    expect(turnResult(turn({ compared: false, commitCount: 0, files: 0, checks: [] }))).not.toContain("sem mudança");
    expect(turnResult(turn({ commitCount: 0, files: 0, checks: [] }))).toContain("sem mudança em arquivos");
  });

  it("adds the day up and groups it by project, oldest first", () => {
    const turns = [turn({ task: "terceiro" }), turn({ project: "Trilhas", agent: "codex", task: null }), turn({ task: "primeiro" })];
    expect(daySummary(turns)).toMatch(/^3 pedidos · .+ de agentes · 3 commits$/);
    expect(daySummary([])).toBe("Nenhum pedido terminado neste dia.");
    const lines = dayMarkdown(turns).split("\n");
    expect(lines.map((line) => line.split(" (")[0])).toEqual(["**Horta**", "- primeiro", "- terceiro", "", "**Trilhas**", "- pedido sem texto"]);
  });

  it("walks days across months", () => {
    expect([shiftDay("2026-12-01", -1), shiftDay("2026-12-31", 1)]).toEqual(["2026-11-30", "2027-01-01"]);
  });
});
