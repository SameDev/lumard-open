import { t, type MessageKey } from "../i18n/index.js";
type Arguments = Record<string, unknown>;

const headlineMax = 60;

/** Only short single-line text fits a headline. Anything else stays out of it and is read in the fields. */
function short(args: Arguments, name: string): string {
  const value = args[name];
  if (typeof value === "number") return String(value);
  return typeof value === "string" && value.trim() && value.length <= headlineMax && !/[\n\r]/.test(value) ? value.trim() : "";
}

function quoted(args: Arguments, name: string, before: string, fallback: string): string {
  const value = short(args, name);
  return value ? `${before} "${value}"?` : fallback;
}

function choice(args: Arguments, name: string, options: Record<string, string>, fallback: string): string {
  const value = args[name];
  return typeof value === "string" && Object.hasOwn(options, value) ? options[value]! : fallback;
}

const agents: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" };
const agentName = (args: Arguments) => choice(args, "agent", agents, t("headlines.someAgent"));

const headlines: Record<string, (args: Arguments) => string> = {
  "agent.delegate": (args) => t("headlines.delegate", { agent: agentName(args) }),
  "agent.handoff": (args) => t("headlines.handoff", { agent: agentName(args) }),
  "agent.open_diagnostics": (args) => t("headlines.openDiagnostics", { agent: agentName(args) }),
  "agent.open_project": (args) => t("headlines.openAgent", { agent: agentName(args) }),
  "agent.read_terminal": () => t("headlines.readTerminal"),
  "agent.run_merge": () => t("headlines.mergeRun"),
  "agent.run_report": () => t("headlines.runReport"),
  "agent.run_stop": () => t("headlines.runStop"),
  "agent.send_terminal_input": () => t("headlines.terminalInput"),
  "clickup.create_task": (args) => quoted(args, "name", t("headlines.clickupCreateNamed"), t("headlines.clickupCreate")),
  "clickup.update_task_status": (args) => quoted(args, "status", t("headlines.clickupStatusNamed"), t("headlines.clickupStatus")),
  "code.edit": (args) => quoted(args, "path", t("headlines.editFileNamed"), t("headlines.editFile")),
  "code.run": () => t("headlines.runCode"),
  "desktop.focus_window": (args) => quoted(args, "app", t("headlines.focusWindowNamed"), t("headlines.focusWindow")),
  "desktop.open_app": (args) => quoted(args, "app", t("headlines.openAppNamed"), t("headlines.openApp")),
  "desktop.open_url": () => t("headlines.openUrl"),
  "desktop.set_workspace": (args) => (short(args, "number") ? t("headlines.workspaceNumber", { number: short(args, "number") }) : t("headlines.workspace")),
  "filesystem.read_file": (args) => quoted(args, "path", t("headlines.readFileNamed"), t("headlines.readFile")),
  "filesystem.write_file": (args) => quoted(args, "path", t("headlines.writeFileNamed"), t("headlines.writeFile")),
  "focus.cancel": () => t("headlines.focusCancel"),
  "focus.finish": () => t("headlines.focusFinish"),
  "focus.pause": () => t("headlines.focusPause"),
  "focus.resume": () => t("headlines.focusResume"),
  "focus.start": (args) => quoted(args, "goal", t("headlines.focusStartNamed"), t("headlines.focusStart")),
  "infra.container_action": (args) => quoted(args, "container", choice(args, "action", { start: t("headlines.containerStart"), stop: t("headlines.containerStop"), restart: t("headlines.containerRestart") }, t("headlines.containerChangeNamed")), t("headlines.containerChange")),
  "infra.container_remove": (args) => quoted(args, "container", t("headlines.containerRemoveNamed"), t("headlines.containerRemove")),
  "knowledge.add_source": () => t("headlines.knowledgeAdd"),
  "knowledge.index": () => t("headlines.knowledgeIndex"),
  "knowledge.remove_source": () => t("headlines.knowledgeRemove"),
  "knowledge.set_embedding_model": () => t("headlines.knowledgeModel"),
  "media.control": (args) => choice(args, "action", { pause: t("headlines.mediaPause"), resume: t("headlines.mediaResume"), next: t("headlines.mediaNext"), previous: t("headlines.mediaPrevious") }, t("headlines.mediaControl")),
  "media.generate": () => t("headlines.mediaGenerate"),
  "media.play_playlist": (args) => quoted(args, "playlist", t("headlines.playlistNamed"), t("headlines.playlist")),
  "media.play_track": (args) => quoted(args, "track", t("headlines.trackNamed"), t("headlines.track")),
  "memory.forget": () => t("headlines.memoryForget"),
  "memory.save": (args) => quoted(args, "title", t("headlines.memorySaveNamed"), t("headlines.memorySave")),
  "obsidian.write_note": (args) => quoted(args, "path", t("headlines.noteNamed"), t("headlines.note")),
  "power.action": (args) => choice(args, "action", { poweroff: t("headlines.powerOff"), reboot: t("headlines.powerReboot"), suspend: t("headlines.powerSuspend") }, t("headlines.power")),
  "power.cancel": () => t("headlines.powerCancel"),
  "power.wake_device": (args) => quoted(args, "device", t("headlines.wakeNamed"), t("headlines.wake")),
  "process.kill": (args) => quoted(args, "name", t("headlines.killNamed"), t("headlines.kill")),
  "project.update_path": () => t("headlines.projectPath"),
  "protocol.delete_custom": () => t("headlines.protocolDelete"),
  "protocol.save_custom": (args) => quoted(args, "name", t("headlines.protocolSaveNamed"), t("headlines.protocolSave")),
  "routine_alert.save": (args) => quoted(args, "title", t("headlines.alertSaveNamed"), t("headlines.alertSave")),
  "routine_alert.skip_today": (args) => (args.skip === false ? t("headlines.alertResume") : t("headlines.alertSkip")),
  "system.protocol": (args) => quoted(args, "protocol", t("headlines.protocolRunNamed"), t("headlines.protocolRun")),
  "task.create": (args) => quoted(args, "title", t("headlines.taskCreateNamed"), t("headlines.taskCreate")),
  "task.update": (args) => choice(args, "status", { completed: t("headlines.taskComplete"), open: t("headlines.taskReopen") }, t("headlines.taskUpdate")),
  "telegram.send_message": () => t("headlines.telegram"),
  "undo.apply": () => t("headlines.undo")
};

const labels: Partial<Record<string, MessageKey>> = {
  acceptance: "fields.acceptance", action: "fields.action", agent: "common.agent", app: "fields.app", args: "fields.args", autoChecks: "fields.autoChecks", autonomy: "fields.autonomy",
  category: "fields.category", chatId: "fields.chatId", container: "fields.container", content: "fields.content", context: "fields.context", cycles: "focus.cycles", deadline: "fields.deadline", delaySeconds: "fields.delaySeconds",
  description: "fields.description", details: "fields.details", device: "fields.device", enabled: "fields.enabled", evidence: "fields.evidence", goal: "focus.goal", id: "fields.id", isolated: "fields.isolated",
  message: "routineAlerts.message", model: "common.model", name: "projects.name", newString: "fields.newString", nextStep: "focus.nextStep", note: "fields.note", number: "fields.number", objective: "focus.goal", oldString: "fields.oldString", outcome: "focus.result", path: "fields.path", phrases: "fields.phrases",
  playlist: "fields.playlist", priority: "common.priority", program: "fields.program", project: "common.project", projectId: "fields.projectId", projectName: "common.project", prompt: "fields.prompt", protocol: "fields.protocol", query: "fields.query",
  replaceAll: "fields.replaceAll", signal: "fields.signal", site: "fields.site", source: "fields.source", status: "fields.status", steps: "fields.steps", text: "fields.text", timeOfDay: "routineAlerts.time", title: "routineAlerts.titleField", track: "fields.track",
  url: "fields.url", weekdays: "routineAlerts.weekdays"
};

/** A tool this list does not know keeps its real name, so nothing is described by guesswork. */
export function decisionHeadline(toolName: string, args: Arguments): string {
  return Object.hasOwn(headlines, toolName) ? headlines[toolName]!(args) : t("headlines.unknown", { tool: toolName });
}

export function fieldLabel(name: string): string {
  const key = Object.hasOwn(labels, name) ? labels[name] : undefined;
  return key ? t(key) : name;
}
