import { t } from "../i18n/index.js";
import type { GitFile } from "@lumard/contracts";

export type GitGroups = { conflicts: GitFile[]; staged: GitFile[]; changes: GitFile[] };

export function groupGitFiles(files: GitFile[]): GitGroups {
  return {
    conflicts: files.filter((file) => file.conflicted),
    staged: files.filter((file) => file.staged),
    changes: files.filter((file) => file.unstaged || file.untracked)
  };
}

export function gitFileLetter(file: GitFile, side: "staged" | "changes"): string {
  if (file.untracked) return "U";
  const letter = side === "staged" ? file.index : file.worktree;
  return letter.trim() || "?";
}

export function gitSyncLabel(ahead: number, behind: number, upstream: string | null): string {
  if (!upstream) return t("git.noUpstream");
  if (!ahead && !behind) return t("git.upToDate");
  return [ahead ? `↑${ahead}` : "", behind ? `↓${behind}` : ""].filter(Boolean).join(" ");
}
