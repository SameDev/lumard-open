import { describe, expect, it } from "vitest";
import type { AgentRun, AgentSession, TerminalDescriptor } from "@lumard/contracts";
import { buildMission, checkText, missionSummary, permissionHeight, pillHeadline, pillSize, tightestUsage } from "./mission.js";

const now = Date.parse("2026-12-28T15:00:00Z");

const run = (overrides: Partial<AgentRun> = {}): AgentRun => ({
  id: "r1", fullId: "r1-full", agent: "claude", project: "Horta", state: "running", stateReason: "produzindo saída",
  startedAt: "2026-12-28T14:00:00Z", terminalId: "t1", task: "faz x", ...overrides
});

const session = (overrides: Partial<AgentSession> = {}): AgentSession => ({
  pid: 42, agent: "claude", project: "Loja", cwd: "/p/loja", branch: "main", changedFiles: 2, state: "working",
  since: "2026-12-28T14:30:00Z", startedAt: "2026-12-28T13:00:00Z", task: "corrige o CI", question: null, permission: null, conflict: null, pull: null, ...overrides
});

const terminal = (overrides: Partial<TerminalDescriptor> = {}): TerminalDescriptor => ({
  id: "t1", kind: "claude", title: "Claude Code", projectId: null, cwd: "/p/trilhas", running: true, ...overrides
});

describe("buildMission", () => {
  it("puts pending questions, stalls and limits first and quiet work under working", () => {
    const mission = buildMission([
      run({ fullId: "a", state: "waiting_for_input", inputHint: "permission" }),
      run({ fullId: "b", state: "waiting_for_input", inputHint: "stalled" }),
      run({ fullId: "c", limitReached: true }),
      run({ fullId: "d", state: "waiting_for_input", inputHint: null }),
      run({ fullId: "e", state: "waiting_for_input", inputHint: "turn_done" })
    ], [session({ state: "needs_you", question: "quer rodar Bash" })], [], now);
    expect(mission.needsYou.map((item) => item.key)).toEqual(["run-a", "run-b", "run-c", "session-42"]);
    expect(mission.needsYou.at(-1)?.text).toBe("quer rodar Bash");
    expect(mission.working.map((item) => item.key)).toEqual(["run-d"]);
    expect(mission.done.map((item) => item.key)).toEqual(["run-e"]);
  });

  it("keeps finished runs only until reviewed or a day old", () => {
    const mission = buildMission([
      run({ fullId: "fresh", state: "completed" }),
      run({ fullId: "reviewed", state: "completed", review: { decision: "accepted", at: "2026-12-28T14:10:00Z" } }),
      run({ fullId: "old", state: "completed", startedAt: "2026-12-26T14:00:00Z" })
    ], [], [], now);
    expect(mission.done.map((item) => item.key)).toEqual(["run-fresh"]);
  });

  it("counts a Lumard terminal once and leaves plain shells out", () => {
    const mission = buildMission([run()], [], [terminal(), terminal({ id: "t2" }), terminal({ id: "t3", kind: "shell" }), terminal({ id: "t4", running: false })], now);
    expect(mission.working).toHaveLength(1);
    expect(mission.open.map((item) => item.key)).toEqual(["terminal-t2"]);
    expect(mission.open[0]?.project).toBe("trilhas");
  });

  it("says plainly when nothing reports what an agent is doing", () => {
    const mission = buildMission([], [session({ state: "unknown", since: null, task: null })], [], now);
    expect(mission.open[0]?.text).toContain("sem detalhe");
    expect(mission.open[0]?.detail).toBe("main · 2 arquivos alterados");
  });

  it("summarizes the machine in one line", () => {
    expect(missionSummary(buildMission([], [], [], now))).toBe("nenhum agente na máquina");
    expect(missionSummary(buildMission([run()], [session({ state: "needs_you" })], [], now))).toBe("2 agentes · 1 precisa de você · 1 rodando");
  });

  it("words a session by its state when there is no task to show", () => {
    const text = (state: AgentSession["state"], question: string | null = null) => Object.values(buildMission([], [session({ state, question, task: null })], [], now)).flat()[0]?.text;
    expect(text("done")).toContain("terminou");
    expect(text("working")).toBe("trabalhando");
    expect(text("needs_you")).toBe("esperando sua resposta");
    expect(text("needs_you", "Claude needs your permission to use Bash")).toBe("quer permissão para usar Bash");
  });
});

describe("pill", () => {
  it("names who needs the user before anything else", () => {
    const headline = (...states: AgentSession["state"][]) => pillHeadline(buildMission([], states.map((state, index) => session({ pid: index + 1, state })), [], now));
    expect(headline()).toBe("nenhum agente");
    expect(headline("unknown")).toBe("1 agente aberto");
    expect(headline("working", "working", "done")).toBe("2 rodando · 1 pronto");
    expect(headline("working", "needs_you")).toBe("Loja precisa de você");
    expect(headline("needs_you", "needs_you")).toBe("2 precisam de você");
  });

  it("grows with the list up to six rows", () => {
    expect(pillSize(false, 9, false)).toEqual(pillSize(false, 5, false));
    expect(pillSize(false, 2, true).width).toBeGreaterThan(pillSize(false, 2, false).width);
    expect(pillSize(true, 2, false).height).toBe(198);
    expect(pillSize(true, 9, false)).toEqual(pillSize(true, 6, true));
  });

  it("makes room for usage and picks the plan closest to its limit", () => {
    expect(pillSize(true, 2, false, 2).height).toBe(pillSize(true, 2, false).height + 81);
    expect(pillSize(false, 2, false, 1).width).toBeGreaterThan(pillSize(false, 2, false).width);
    const plan = (agent: string, ...used: number[]) => ({ agent, updatedAt: "", windows: used.map((usedPercent) => ({ label: "5h" as const, usedPercent, resetsAt: "" })) });
    const permission = { id: "1-1", tool: "Bash", text: "npm test", blocked: null, careful: false };
    expect(permissionHeight(permission)).toBe(89);
    expect(permissionHeight({ ...permission, text: "x\n".repeat(30) })).toBe(152);
    expect(pillSize(true, 2, true, 0, 89).height).toBe(287);
    expect(pillSize(true, 6, true, 2, 152).height).toBe(600);
    expect(tightestUsage([])).toBeNull();
    expect(tightestUsage([plan("claude", 20, 41), plan("codex", 60, 5), plan("agy")])?.agent).toBe("codex");
  });

  it("warns about the same file and only notes the same folder", () => {
    const mission = (conflict: AgentSession["conflict"]) => buildMission([], [session({ conflict })], [], now);
    const clash = mission({ agents: ["codex"], files: ["src/a.ts", "b.ts"] });
    expect(clash.working[0]?.clash).toBe("Codex também mudou src/a.ts e b.ts");
    expect(pillHeadline(clash)).toBe("conflito em Loja");
    expect(mission({ agents: ["claude"], files: ["a.ts"] }).working[0]?.clash).toBe("outra sessão do Claude Code também mudou a.ts");
    const shared = mission({ agents: ["codex"], files: [] });
    expect(shared.working[0]).toMatchObject({ clash: "", detail: "main · 2 arquivos alterados · mesma pasta que Codex" });
    expect(pillHeadline(shared)).toBe("1 rodando");
  });

  it("shows the pull request of the branch a session is on", () => {
    const mission = buildMission([], [session({ pull: { number: 5, ci: "failed" } })], [], now);
    expect(mission.working[0]?.detail).toBe("main · 2 arquivos alterados · PR #5, CI falhou");
  });

  it("never calls a check passed when that was not seen", () => {
    const check = (passed: boolean | null, outdated = false) => checkText({ command: "npm test", passed, outdated });
    expect([check(true), check(true, true), check(false), check(null)]).toEqual(["passou", "passou, mas há mudança depois", "falhou", "rodou, resultado não confirmado"]);
  });
});
