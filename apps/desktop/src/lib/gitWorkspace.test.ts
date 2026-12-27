import { describe, expect, it } from "vitest";
import type { GitFile } from "@lumard/contracts";
import { gitFileLetter, gitSyncLabel, groupGitFiles } from "./gitWorkspace.js";

const base: GitFile = { path: "a", originalPath: null, index: " ", worktree: " ", staged: false, unstaged: false, untracked: false, conflicted: false };

describe("git workspace helpers", () => {
  it("shows a file in both lists when it is partly staged", () => {
    const both = { ...base, path: "both", index: "M", worktree: "M", staged: true, unstaged: true };
    const fresh = { ...base, path: "new", index: "?", worktree: "?", untracked: true };
    const clash = { ...base, path: "clash", index: "U", worktree: "U", conflicted: true };
    const groups = groupGitFiles([both, fresh, clash]);
    expect(groups.staged.map((file) => file.path)).toEqual(["both"]);
    expect(groups.changes.map((file) => file.path)).toEqual(["both", "new"]);
    expect(groups.conflicts.map((file) => file.path)).toEqual(["clash"]);
  });

  it("labels files per side and sync state", () => {
    expect(gitFileLetter({ ...base, index: "A", staged: true }, "staged")).toBe("A");
    expect(gitFileLetter({ ...base, worktree: "M", unstaged: true }, "changes")).toBe("M");
    expect(gitFileLetter({ ...base, untracked: true }, "changes")).toBe("U");
    expect(gitSyncLabel(0, 0, null)).toBe("sem upstream");
    expect(gitSyncLabel(0, 0, "origin/main")).toBe("em dia");
    expect(gitSyncLabel(2, 1, "origin/main")).toBe("↑2 ↓1");
  });
});
