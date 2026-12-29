import type { AgentHistoryTurn } from "@lumard/contracts";
import { formatElapsed } from "./agentReview.js";
import { agentNames, changedFilesText } from "./mission.js";

const duration = (turn: AgentHistoryTurn) => Math.max(0, Date.parse(turn.endedAt) - Date.parse(turn.startedAt));
const commitsText = (count: number) => (count === 1 ? "1 commit" : `${count} commits`);

function checksText(checks: AgentHistoryTurn["checks"]): string {
  const failed = checks.filter((check) => check.passed === false);
  if (failed.length) return `falhou: ${failed.map((check) => check.command).join(", ")}`;
  const passed = checks.filter((check) => check.passed === true);
  return passed.length ? `passou: ${passed.map((check) => check.command).join(", ")}` : "";
}

export function turnResult(turn: AgentHistoryTurn): string {
  const changes = turn.compared
    ? [turn.commitCount ? commitsText(turn.commitCount) : "", changedFilesText(turn.files)].filter(Boolean).join(" · ") || "sem mudança em arquivos"
    : "";
  return [formatElapsed(duration(turn)), changes, checksText(turn.checks)].filter(Boolean).join(" · ");
}

export function daySummary(turns: AgentHistoryTurn[]): string {
  if (!turns.length) return "Nenhum pedido terminado neste dia.";
  const commits = turns.reduce((total, turn) => total + turn.commitCount, 0);
  const worked = turns.reduce((total, turn) => total + duration(turn), 0);
  return [turns.length === 1 ? "1 pedido" : `${turns.length} pedidos`, `${formatElapsed(worked)} de agentes`, commits ? commitsText(commits) : ""].filter(Boolean).join(" · ");
}

/** Text ready to paste in a daily: one block per project, oldest first. */
export function dayMarkdown(turns: AgentHistoryTurn[]): string {
  const projects = new Map<string, AgentHistoryTurn[]>();
  for (const turn of [...turns].reverse()) projects.set(turn.project, [...(projects.get(turn.project) ?? []), turn]);
  return [...projects].map(([project, items]) => [`**${project}**`, ...items.map((turn) => `- ${turn.task ?? "pedido sem texto"} (${[agentNames[turn.agent] ?? turn.agent, turnResult(turn)].join(" · ")})`)].join("\n")).join("\n\n");
}

/** Moves a `YYYY-MM-DD` without touching time zones. */
export function shiftDay(date: string, days: number): string {
  const moved = new Date(`${date}T00:00:00Z`);
  moved.setUTCDate(moved.getUTCDate() + days);
  return moved.toISOString().slice(0, 10);
}
