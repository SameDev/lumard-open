import type { AgentPermission, AgentRun, AgentSession, AgentTurnReport, AgentUsage, TerminalDescriptor } from "@lumard/contracts";
import { isRunActive, needsAnswer } from "./agentReview.js";
import { ciText } from "./pulls.js";

export type MissionGroup = "needsYou" | "working" | "done" | "open";

export type MissionSource =
  | { kind: "run"; run: AgentRun }
  | { kind: "session"; session: AgentSession }
  | { kind: "terminal"; terminal: TerminalDescriptor };

export interface MissionItem {
  key: string;
  group: MissionGroup;
  agent: string;
  project: string;
  text: string;
  detail: string;
  since: string | null;
  /** Another agent edited the same file in this turn. */
  clash: string;
  source: MissionSource;
}

export const agentNames: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" };

const reviewWindowMs = 24 * 60 * 60 * 1000;

const sessionGroup: Record<AgentSession["state"], MissionGroup> = {
  needs_you: "needsYou",
  working: "working",
  done: "done",
  open: "open",
  unknown: "open"
};

function runGroup(run: AgentRun, now: number): MissionGroup | null {
  if (isRunActive(run)) {
    if (needsAnswer(run) || run.limitReached || run.inputHint === "stalled") return "needsYou";
    return run.inputHint === "turn_done" ? "done" : "working";
  }
  if (run.review || now - Date.parse(run.startedAt) > reviewWindowMs) return null;
  return "done";
}

function runDetail(run: AgentRun): string {
  const parts = [run.branch, ...(isRunActive(run) && !run.inputHint ? [] : [run.stateReason])];
  if (run.checks?.length) parts.push(`${run.checks.filter((check) => check.exitCode === 0 && !check.timedOut).length}/${run.checks.length} verificações passaram`);
  return parts.filter(Boolean).join(" · ");
}

export function changedFilesText(count: number | null): string {
  if (!count) return "";
  return count === 1 ? "1 arquivo alterado" : `${count} arquivos alterados`;
}

function questionText(question: string): string {
  const tool = /^Claude needs your permission to use (.+)$/.exec(question)?.[1];
  return tool ? `quer permissão para usar ${tool}` : question;
}

function sessionText(session: AgentSession): string {
  if (session.state === "needs_you" && session.question) return questionText(session.question);
  if (session.task) return session.task;
  if (session.state === "needs_you") return "esperando sua resposta";
  if (session.state === "done") return "terminou, esperando a próxima instrução";
  if (session.state === "unknown") return "aberto, sem detalhe do que está fazendo";
  if (session.state === "open") return "aberto, esperando a primeira instrução";
  return "trabalhando";
}

const listNames = new Intl.ListFormat("pt-BR", { type: "conjunction" });
const conflictNames = (agents: string[]) => listNames.format([...new Set(agents)].map((agent) => agentNames[agent] ?? agent));

const pullText = ({ pull }: AgentSession) => (pull ? [`PR #${pull.number}`, ciText(pull.ci)].filter(Boolean).join(", ") : "");

function sharedFolderText({ conflict }: AgentSession): string {
  return conflict && !conflict.files.length ? `mesma pasta que ${conflictNames(conflict.agents)}` : "";
}

function clashText({ agent, conflict }: AgentSession): string {
  if (!conflict?.files.length) return "";
  const same = conflict.agents.every((other) => other === agent);
  const who = same ? `outra sessão do ${conflictNames(conflict.agents)}` : conflictNames(conflict.agents);
  return `${who} também mudou ${listNames.format(conflict.files)}`;
}

export const clashing = (mission: Record<MissionGroup, MissionItem[]>) => Object.values(mission).flat().filter((item) => item.clash);

/** Every agent on the machine, once each, oldest first inside its group. */
export function buildMission(runs: AgentRun[], sessions: AgentSession[], terminals: TerminalDescriptor[], now: number): Record<MissionGroup, MissionItem[]> {
  const items: MissionItem[] = [];
  for (const run of runs) {
    const group = runGroup(run, now);
    if (group) items.push({ key: `run-${run.fullId}`, group, agent: run.agent, project: run.project, text: run.task, detail: runDetail(run), since: run.startedAt, clash: "", source: { kind: "run", run } });
  }
  const runTerminals = new Set(runs.map((run) => run.terminalId));
  for (const terminal of terminals) {
    if (terminal.kind === "shell" || !terminal.running || runTerminals.has(terminal.id)) continue;
    items.push({ key: `terminal-${terminal.id}`, group: "open", agent: terminal.kind, project: terminal.cwd.split("/").filter(Boolean).at(-1) ?? terminal.title, text: "aberto no terminal do Lumard", detail: "", since: null, clash: "", source: { kind: "terminal", terminal } });
  }
  for (const session of sessions) {
    const detail = [session.branch, changedFilesText(session.changedFiles), pullText(session), sharedFolderText(session)].filter(Boolean).join(" · ");
    items.push({ key: `session-${session.pid}`, group: sessionGroup[session.state], agent: session.agent, project: session.project, text: sessionText(session), detail, since: session.since ?? session.startedAt, clash: clashText(session), source: { kind: "session", session } });
  }
  items.sort((a, b) => (a.since ?? "").localeCompare(b.since ?? ""));
  const pick = (group: MissionGroup) => items.filter((item) => item.group === group);
  return { needsYou: pick("needsYou"), working: pick("working"), done: pick("done"), open: pick("open") };
}

export function missionSummary(mission: Record<MissionGroup, MissionItem[]>): string {
  const total = mission.needsYou.length + mission.working.length + mission.done.length + mission.open.length;
  if (total === 0) return "nenhum agente na máquina";
  const parts = [total === 1 ? "1 agente" : `${total} agentes`];
  if (mission.needsYou.length) parts.push(mission.needsYou.length === 1 ? "1 precisa de você" : `${mission.needsYou.length} precisam de você`);
  if (mission.working.length) parts.push(`${mission.working.length} rodando`);
  return parts.join(" · ");
}

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** The one line of the floating pill: who needs the user, else what is going on. */
export function pillHeadline(mission: Record<MissionGroup, MissionItem[]>): string {
  const { needsYou, working, done, open } = mission;
  if (needsYou.length) return needsYou.length === 1 ? `${needsYou[0]?.project} precisa de você` : `${needsYou.length} precisam de você`;
  const clash = clashing(mission)[0];
  if (clash) return `conflito em ${clash.project}`;
  const parts = [working.length ? `${working.length} rodando` : "", done.length ? plural(done.length, "pronto", "prontos") : ""].filter(Boolean);
  if (parts.length) return parts.join(" · ");
  return open.length ? plural(open.length, "agente aberto", "agentes abertos") : "nenhum agente";
}

/** How many agents the closed pill draws before it stops. */
export const pillMarks = 5;
const visibleRows = 6;
const maxHeight = 600;
const questionColumns = 40;

/** The open question under its row: up to four lines of text, then the buttons. */
export function permissionHeight(permission: AgentPermission): number {
  if (permission.blocked) return 58;
  const lines = permission.text.split("\n").reduce((total, line) => total + Math.max(1, Math.ceil(line.length / questionColumns)), 0);
  return 68 + Math.min(lines, 4) * 21;
}

/** Heights follow the fixed rows of `AgentPill.vue`. */
export function pillSize(expanded: boolean, count: number, urgent: boolean, usageRows = 0, questionHeight = 0): { width: number; height: number } {
  if (!expanded) return { width: (urgent ? 250 : usageRows ? 310 : 170) + Math.min(count, pillMarks) * 28, height: 36 };
  const height = 82 + Math.min(count, visibleRows) * 58 + (usageRows ? usageRows * 34 + 13 : 0) + questionHeight;
  return { width: 420, height: Math.min(height, maxHeight) };
}

/** From here on a limit is worth a look. */
export const usageWarning = 80;

/** The closed pill has room for one plan: the one closest to its limit. */
export function tightestUsage(usage: AgentUsage[]): AgentUsage | null {
  const highest = (item: AgentUsage) => Math.max(...item.windows.map((window) => window.usedPercent));
  return usage.filter((item) => item.windows.length > 0).sort((a, b) => highest(b) - highest(a))[0] ?? null;
}

export function checkText(check: AgentTurnReport["checks"][number]): string {
  if (check.passed === null) return "rodou, resultado não confirmado";
  if (!check.passed) return "falhou";
  return check.outdated ? "passou, mas há mudança depois" : "passou";
}

export const terminalOf = (item: MissionItem) => (item.source.kind === "run" ? item.source.run.terminalId : item.source.kind === "terminal" ? item.source.terminal.id : "");
