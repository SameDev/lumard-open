import { describe, expect, it } from "vitest";
import type { AgentRun, AgentRunReport } from "@lumard/contracts";
import { buildDelegation, diffLineClass, formatBytes, formatElapsed, needsAnswer, reviewFiles, splitDiff } from "./agentReview.js";

const run = (patch: Partial<AgentRun>): AgentRun => ({ id: "a", fullId: "a", agent: "claude", project: "P", state: "running", stateReason: "", startedAt: "", terminalId: "t", task: "x", ...patch });

describe("reviewFiles", () => {
  it("lists the run's own files before the ones that were already dirty, with line stats", () => {
    const report = {
      git: {
        changedBySession: ["a.ts", "b.ts"],
        touchedPreexisting: ["c.ts"],
        lineStats: [{ path: "a.ts", added: 3, deleted: 1 }, { path: "c.ts", added: null, deleted: null }]
      }
    } as unknown as AgentRunReport;
    expect(reviewFiles(report)).toEqual([
      { path: "a.ts", added: 3, deleted: 1, preexisting: false },
      { path: "b.ts", added: null, deleted: null, preexisting: false },
      { path: "c.ts", added: null, deleted: null, preexisting: true }
    ]);
  });
});

describe("needsAnswer", () => {
  it("only flags a waiting run that shows a permission prompt", () => {
    expect(needsAnswer(run({ state: "waiting_for_input", inputHint: "permission" }))).toBe(true);
    expect(needsAnswer(run({ state: "waiting_for_input", inputHint: "stalled" }))).toBe(false);
    expect(needsAnswer(run({ state: "running", inputHint: "permission" }))).toBe(false);
  });
});

describe("formatElapsed", () => {
  it("scales from seconds to hours", () => {
    expect(formatElapsed(12_000)).toBe("12 s");
    expect(formatElapsed(5 * 60_000 + 3_000)).toBe("5 min");
    expect(formatElapsed(72 * 60_000)).toBe("1 h 12 min");
    expect(formatElapsed(-5)).toBe("0 s");
  });
});

describe("diffLineClass", () => {
  it("tells additions, deletions and hunks apart without mistaking file headers", () => {
    expect(diffLineClass("+novo")).toBe("add");
    expect(diffLineClass("-velho")).toBe("del");
    expect(diffLineClass("@@ -1 +1 @@")).toBe("hunk");
    expect(diffLineClass("+++ b/a.ts")).toBe("plain");
    expect(diffLineClass(" contexto")).toBe("plain");
  });
});

describe("splitDiff", () => {
  const diff = ["diff --git a/a.ts b/a.ts", "--- a/a.ts", "+++ b/a.ts", "@@ -1,3 +1,4 @@", " igual", "-velho um", "-velho dois", "+novo um", " fim", "+extra"].join("\n");

  it("pairs removed and added lines side by side and keeps context on both sides", () => {
    const rows = splitDiff(diff);
    expect(rows.filter((row) => row.kind === "meta")).toHaveLength(3);
    const body = rows.filter((row) => row.kind !== "meta");
    expect(body.map((row) => row.kind)).toEqual(["hunk", "context", "change", "change", "context", "change"]);
    expect(body[2]).toMatchObject({ left: "velho um", right: "novo um", leftChanged: true, rightChanged: true });
    expect(body[3]).toMatchObject({ left: "velho dois", right: "", leftChanged: true, rightChanged: false });
    expect(body[5]).toMatchObject({ left: "", right: "extra", leftChanged: false, rightChanged: true });
  });

  it("shows a new file as additions only", () => {
    const rows = splitDiff("novo arquivo (2 linhas)\n+a\n+b");
    expect(rows[0]?.kind).toBe("meta");
    expect(rows.slice(1).every((row) => row.kind === "meta")).toBe(true);
  });
});

describe("buildDelegation", () => {
  it("trims the objective, splits criteria by line and only links dependencies when isolated", () => {
    expect(buildDelegation({ project: "lumard", agent: "claude", objective: "  faz x ", criteria: "a\n\n  b  \n", repo: "core", isolated: true, linkDependencies: true })).toEqual({
      project: "lumard", agent: "claude", objective: "faz x", acceptance: ["a", "b"], repo: "core", isolated: true, linkDependencies: true
    });
    const plain = buildDelegation({ project: "p", agent: "codex", objective: "y", criteria: "", isolated: false, linkDependencies: true });
    expect(plain).toEqual({ project: "p", agent: "codex", objective: "y", isolated: false });
    expect(buildDelegation({ project: "p", agent: "codex", objective: "y", criteria: "", isolated: false, linkDependencies: false, autoChecks: true })).toMatchObject({ autoChecks: true });
  });
});

describe("formatBytes", () => {
  it("scales to a readable unit", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(250 * 1024 * 1024)).toBe("250 MB");
  });
});
