import { describe, expect, it } from "vitest";
import {
  gitBranchesSchema,
  gitCommitInputSchema,
  gitLogSchema,
  gitStatusSchema,
  routineAlertInputSchema,
  createMemoryInputSchema,
  createRoutineInputSchema,
  createTaskInputSchema,
  infraSnapshotSchema,
  agentRunReportSchema,
  agentHooksSchema,
  agentRunsResponseSchema,
  agentSessionsResponseSchema,
  agentUsageResponseSchema,
  protocolsResponseSchema,
  pullStatusSchema,
  protocolOutcomeSchema,
  sendMessageInputSchema,
  sitrepResponseSchema,
  updateMemoryInputSchema,
  updateRoutineInputSchema
} from "./index.js";

describe("contracts", () => {
  it("applies safe defaults to a message request", () => {
    const parsed = sendMessageInputSchema.parse({ content: "oi" });
    expect(parsed.mode).toBe("auto");
    expect(parsed.voice).toBe(false);
  });

  it("rejects empty messages", () => {
    expect(() => sendMessageInputSchema.parse({ content: " " })).toThrow();
  });

  it("validates bounded local workspace records", () => {
    expect(createTaskInputSchema.parse({ title: "Revisar prioridades" }).priority).toBe("normal");
    expect(createMemoryInputSchema.parse({ category: "decision", title: "Modo local", content: "Preferir processamento local." }).category).toBe("decision");
    expect(() => createRoutineInputSchema.parse({ name: "", prompt: "" })).toThrow();
  });

  it("captures an optional source session on creation but never on update", () => {
    expect(createMemoryInputSchema.parse({ category: "decision", title: "x", content: "y", sourceSessionId: "s1" }).sourceSessionId).toBe("s1");
    expect(() => updateMemoryInputSchema.parse({ sourceSessionId: "s1" })).toThrow();
  });

  it("validates the routine schedule time format", () => {
    expect(createRoutineInputSchema.parse({ name: "Briefing", prompt: "Veja minhas tarefas.", dailyAt: "08:00" }).dailyAt).toBe("08:00");
    expect(() => createRoutineInputSchema.parse({ name: "Briefing", prompt: "x", dailyAt: "8:00" })).toThrow();
    expect(() => createRoutineInputSchema.parse({ name: "Briefing", prompt: "x", dailyAt: "25:00" })).toThrow();
    expect(updateRoutineInputSchema.parse({ dailyAt: null }).dailyAt).toBeNull();
    expect(updateRoutineInputSchema.parse({ enabled: false })).toEqual({ enabled: false });
  });

  it("validates the routine event trigger against the curated allowlist", () => {
    expect(createRoutineInputSchema.parse({ name: "Vigia", prompt: "x", eventTrigger: "tool.failed" }).eventTrigger).toBe("tool.failed");
    expect(() => createRoutineInputSchema.parse({ name: "Vigia", prompt: "x", eventTrigger: "assistant.token" })).toThrow();
    expect(updateRoutineInputSchema.parse({ eventTrigger: null }).eventTrigger).toBeNull();
  });

  it("validates sitrep and protocol outcome contracts", () => {
    const sitrep = sitrepResponseSchema.parse({
      spoken: "Bom dia, Ana.",
      dirtyProjects: ["loja-exemplo"],
      dockerContainers: ["postgres-1"],
      openTasksCount: 3,
      pendingConfirmationsCount: 1,
      remindersCount: 0,
      system: {
        uptimeSeconds: 3600,
        memory: { freeBytes: 1024, totalBytes: 4096 },
        cpuLoad: { load1m: 0.5, load5m: 0.3, load15m: 0.2 }
      }
    });
    expect(sitrep.spoken).toContain("Ana");

    const protocol = protocolOutcomeSchema.parse({
      success: true,
      protocol: "focus",
      message: "Modo foco ativado.",
      actionsTaken: ["Spotify play", "Opened VS Code"]
    });
    expect(protocol.success).toBe(true);
    expect(protocol.actionsTaken).toHaveLength(2);
  });

  it("validates the infra snapshot contract", () => {
    const snapshot = infraSnapshotSchema.parse({
      generatedAt: "2026-10-08T21:00:00Z",
      sources: [
        {
          id: "docker",
          label: "Docker local",
          online: true,
          error: null,
          host: {
            cpuPercent: 12.5,
            temperatureCelsius: null,
            memoryUsedBytes: 8,
            memoryTotalBytes: 32,
            diskUsedBytes: 1,
            diskTotalBytes: 2,
            netRxBytes: 10,
            netTxBytes: 5,
            uptimeSeconds: 60
          },
          containers: [
            { id: "abc", name: "db", image: "postgres", state: "running", status: "Up", cpuPercent: 1.5, memoryBytes: 1024, ports: ["5432/tcp"], controllable: true }
          ]
        },
        { id: "casaos", label: "CasaOS", online: false, error: "fora do ar", host: null, containers: [] }
      ]
    });
    expect(snapshot.sources[1]?.online).toBe(false);
    expect(() => infraSnapshotSchema.parse({ generatedAt: "x", sources: [{ id: "x" }] })).toThrow();
  });

  it("validates the protocols listing contract", () => {
    const listing = protocolsResponseSchema.parse({
      builtin: [{ id: "foco", name: "Foco", phrases: ["protocolo foco"] }],
      custom: [{ id: "estudo", name: "Estudo", phrases: ["protocolo estudo"], steps: [{ tool: "desktop.open_app", input: { app: "obsidian" } }] }]
    });
    expect(listing.custom[0]?.steps).toHaveLength(1);
    expect(() => protocolsResponseSchema.parse({ builtin: [], custom: [{ id: "x" }] })).toThrow();
  });

  it("validates the agent session contract", () => {
    const session = { pid: 42, agent: "claude", project: "Horta", cwd: "/p/horta", branch: "main", changedFiles: 2, state: "needs_you", since: "2026-12-28T12:00:00Z", startedAt: "2026-12-28T11:00:00Z", task: null, question: "quer rodar Bash", permission: { id: "7-9", tool: "Bash", text: "npm test", blocked: null, careful: false }, conflict: { agents: ["codex"], files: ["src/a.ts"] }, pull: { number: 5, ci: "running" } };
    expect(agentSessionsResponseSchema.parse({ sessions: [session] }).sessions[0]?.state).toBe("needs_you");
    expect(() => agentSessionsResponseSchema.parse({ sessions: [{ ...session, state: "waiting" }] })).toThrow();
  });

  it("validates the pull request contract", () => {
    const pull = { repository: "ana/horta", number: 5, title: "Troca o total", url: "https://github.com/ana/horta/pull/5", branch: "total", draft: false, ci: "failed", failedChecks: ["web"], review: "none", conflicting: false, updatedAt: "2026-12-28T12:00:00Z" };
    expect(pullStatusSchema.parse({ enabled: true, checkedAt: null, failed: false, pulls: [pull] }).pulls[0]?.ci).toBe("failed");
    expect(() => pullStatusSchema.parse({ enabled: true, checkedAt: null, failed: false, pulls: [{ ...pull, ci: "ok" }] })).toThrow();
  });

  it("validates the agent usage contract", () => {
    const usage = { agent: "claude", windows: [{ label: "5h", usedPercent: 23.5, resetsAt: "2026-12-28T18:00:00Z" }], updatedAt: "2026-12-28T15:00:00Z" };
    expect(agentUsageResponseSchema.parse({ usage: [usage] }).usage[0]?.windows[0]?.usedPercent).toBe(23.5);
    expect(() => agentUsageResponseSchema.parse({ usage: [{ ...usage, windows: [{ label: "1h" }] }] })).toThrow();
  });

  it("validates the agent hooks contract", () => {
    expect(agentHooksSchema.parse({ agent: "claude", status: "missing", path: "/home/ana/.claude/settings.json", backup: null }).status).toBe("missing");
    expect(() => agentHooksSchema.parse({ agent: "claude", status: "ok", path: "x", backup: null })).toThrow();
  });

  it("validates the agent run contracts", () => {
    const run = { id: "abcd1234", fullId: "abcd1234-0000", agent: "claude", project: "Lumard", state: "waiting_for_input", stateReason: "sem saída nova", startedAt: "2026-10-09T12:00:00Z", terminalId: "t1", task: "faz x" };
    const listing = agentRunsResponseSchema.parse({ runs: [run], availableAgents: { claude: true, codex: false } });
    expect(listing.runs[0]?.state).toBe("waiting_for_input");
    expect(() => agentRunsResponseSchema.parse({ runs: [{ ...run, state: "done" }], availableAgents: {} })).toThrow();
    const report = agentRunReportSchema.parse({
      run,
      git: { isGit: true, branch: "main", baselineBranch: "main", headMoved: false, commitsCreated: [], changedBySession: ["a.rs"], touchedPreexisting: [], committedFiles: [], noLongerDirty: [], preexistingUntouchedCount: 2, lineStats: [{ path: "a.rs", added: 3, deleted: null }] },
      agentClaims: null,
      claimMismatch: null,
      notes: ["O Lumard não executa verificações"],
      terminalTail: ""
    });
    expect(report.git.preexistingUntouchedCount).toBe(2);
  });

  it("accepts routine alert times with or without a leading zero and rejects bad ones", () => {
    const base = { title: "Dormir", message: "Cama às 22h30", weekdays: ["seg"] };
    expect(routineAlertInputSchema.parse({ ...base, timeOfDay: "6:15" }).enabled).toBe(true);
    expect(() => routineAlertInputSchema.parse({ ...base, timeOfDay: "24:00" })).toThrow();
    expect(() => routineAlertInputSchema.parse({ ...base, timeOfDay: "22:00", weekdays: [] })).toThrow();
  });

  it("validates the git workspace contracts", () => {
    const file = { path: "a.rs", originalPath: null, index: " ", worktree: "M", staged: false, unstaged: true, untracked: false, conflicted: false };
    const status = gitStatusSchema.parse({ branch: "main", upstream: null, ahead: 0, behind: 0, detached: false, files: [file], truncated: false });
    expect(status.files[0]?.unstaged).toBe(true);
    expect(() => gitStatusSchema.parse({ ...status, files: [{ ...file, staged: "yes" }] })).toThrow();
    expect(gitCommitInputSchema.parse({ message: "  feat: x  " }).message).toBe("feat: x");
    expect(() => gitCommitInputSchema.parse({ message: "   " })).toThrow();
  });

  it("validates the git history and branch contracts", () => {
    const entry = { hash: "a".repeat(40), shortHash: "aaaaaaa", author: "Ana", date: "2026-10-21T10:00:00-03:00", subject: "feat: x" };
    expect(gitLogSchema.parse({ entries: [entry], hasMore: true }).hasMore).toBe(true);
    expect(() => gitLogSchema.parse({ entries: [{ ...entry, subject: 1 }], hasMore: false })).toThrow();
    expect(gitBranchesSchema.parse({ branches: [{ name: "main", current: true, upstream: null }] }).branches).toHaveLength(1);
  });
});
