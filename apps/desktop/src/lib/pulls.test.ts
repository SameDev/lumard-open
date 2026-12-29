import { describe, expect, it } from "vitest";
import type { PullRequest } from "@lumard/contracts";
import { pullState, pullTone, sortPulls } from "./pulls.js";

const pull = (overrides: Partial<PullRequest> = {}): PullRequest => ({
  repository: "ana/horta", number: 1, title: "Troca o total", url: "https://github.com/ana/horta/pull/1", branch: "total", draft: false,
  ci: "passed", failedChecks: [], review: "none", conflicting: false, updatedAt: "2026-12-28T12:00:00Z", ...overrides
});

describe("pulls", () => {
  it("says what holds a pull request back", () => {
    expect(pullState(pull({ ci: "failed", failedChecks: ["web", "lint"], review: "changes_requested", conflicting: true }))).toBe("CI falhou: web, lint · pediram mudanças · conflito com a base");
    expect(pullState(pull({ ci: "none" }))).toBe("sem CI");
    expect(pullTone(pull({ conflicting: true }))).toBe("bad");
  });

  it("puts what needs the user first and drafts last", () => {
    const sorted = sortPulls([
      pull({ number: 1, draft: true, ci: "failed" }),
      pull({ number: 2 }),
      pull({ number: 3, ci: "running" }),
      pull({ number: 4, updatedAt: "2026-12-28T13:00:00Z" }),
      pull({ number: 5, review: "changes_requested" })
    ]);
    expect(sorted.map((item) => item.number)).toEqual([5, 3, 4, 2, 1]);
  });
});
