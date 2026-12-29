import type { MessageKey } from "../i18n/index.js";
import type { AgentRun, AgentRunReport, AgentRunState } from "@lumard/contracts";

export interface ReviewFile {
  path: string;
  added: number | null;
  deleted: number | null;
  preexisting: boolean;
}

export const runStateText: Record<AgentRunState, MessageKey> = {
  created: "runs.stateCreated",
  starting: "runs.stateStarting",
  running: "runs.stateRunning",
  waiting_for_input: "ele.waiting",
  completed: "runs.stateCompleted",
  failed: "runs.stateFailed",
  interrupted: "runs.stateInterrupted",
  unknown: "runs.stateUnknown"
};

export const isRunActive = (run: AgentRun) => run.state === "created" || run.state === "starting" || run.state === "running" || run.state === "waiting_for_input";

export const needsAnswer = (run: AgentRun) => run.state === "waiting_for_input" && run.inputHint === "permission";

export function reviewFiles(report: AgentRunReport): ReviewFile[] {
  const stats = new Map(report.git.lineStats.map((item) => [item.path, item]));
  const row = (path: string, preexisting: boolean): ReviewFile => ({ path, added: stats.get(path)?.added ?? null, deleted: stats.get(path)?.deleted ?? null, preexisting });
  const own = report.git.changedBySession.map((path) => row(path, false));
  const shared = report.git.touchedPreexisting.map((path) => row(path, true));
  return [...own, ...shared];
}

export function formatElapsed(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return `${hours} h ${String(minutes % 60).padStart(2, "0")} min`;
}

export function diffLineClass(line: string): "add" | "del" | "hunk" | "plain" {
  if (line.startsWith("+++") || line.startsWith("---")) return "plain";
  if (line.startsWith("+")) return "add";
  if (line.startsWith("-")) return "del";
  if (line.startsWith("@@")) return "hunk";
  return "plain";
}

export interface SplitRow {
  kind: "hunk" | "context" | "change" | "meta";
  left: string;
  right: string;
  leftChanged: boolean;
  rightChanged: boolean;
  leftLine?: number;
  rightLine?: number;
}

const stripMark = (line: string) => line.slice(1);

export function splitDiff(text: string): SplitRow[] {
  const rows: SplitRow[] = [];
  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  let inHunk = false;
  let removed: Array<{ text: string; line: number }> = [];
  let added: Array<{ text: string; line: number }> = [];
  const flush = () => {
    const count = Math.max(removed.length, added.length);
    for (let index = 0; index < count; index += 1) {
      const left = removed[index];
      const right = added[index];
      rows.push({
        kind: "change",
        left: left?.text ?? "",
        right: right?.text ?? "",
        leftChanged: left !== undefined,
        rightChanged: right !== undefined,
        ...(left ? { leftLine: left.line } : {}),
        ...(right ? { rightLine: right.line } : {})
      });
    }
    removed = [];
    added = [];
  };
  lines.forEach((line, index) => {
    if (line.startsWith("@@")) {
      flush();
      inHunk = true;
      rows.push({ kind: "hunk", left: line, right: line, leftChanged: false, rightChanged: false });
    } else if (!inHunk) {
      rows.push({ kind: "meta", left: line, right: line, leftChanged: false, rightChanged: false });
    } else if (line.startsWith("-")) {
      removed.push({ text: stripMark(line), line: index });
    } else if (line.startsWith("+")) {
      added.push({ text: stripMark(line), line: index });
    } else {
      flush();
      const content = line.startsWith(" ") ? stripMark(line) : line;
      rows.push({ kind: "context", left: content, right: content, leftChanged: false, rightChanged: false, leftLine: index, rightLine: index });
    }
  });
  flush();
  return rows;
}

export interface DelegationForm {
  project: string;
  agent: string;
  objective: string;
  criteria: string;
  repo?: string | undefined;
  isolated: boolean;
  linkDependencies: boolean;
  autonomy?: boolean;
  autoChecks?: boolean;
  taskRef?: { source: "clickup"; id: string };
}

export function buildDelegation(form: DelegationForm): Record<string, unknown> {
  const acceptance = form.criteria.split("\n").map((line) => line.trim()).filter(Boolean);
  return {
    project: form.project,
    agent: form.agent,
    objective: form.objective.trim(),
    ...(acceptance.length ? { acceptance } : {}),
    ...(form.repo ? { repo: form.repo } : {}),
    isolated: form.isolated,
    ...(form.isolated ? { linkDependencies: form.linkDependencies } : {}),
    ...(form.autonomy ? { autonomy: "auto" } : {}),
    ...(form.autoChecks ? { autoChecks: true } : {}),
    ...(form.taskRef ? { taskRef: form.taskRef } : {})
  };
}

export function formatBytes(value: number): string {
  if (value < 1024) return `${value} B`;
  const units = ["KB", "MB", "GB"];
  let amount = value / 1024;
  let unit = 0;
  while (amount >= 1024 && unit < units.length - 1) {
    amount /= 1024;
    unit += 1;
  }
  return `${amount.toFixed(amount < 10 ? 1 : 0)} ${units[unit]}`;
}
