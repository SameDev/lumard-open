<script setup lang="ts">
import { t, type MessageKey } from "../i18n/index.js";
import Ele from "./mascot/Ele.vue";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import type { AgentRun, Project, ProjectRepo, TerminalDescriptor } from "@lumard/contracts";
import "@xterm/xterm/css/xterm.css";
import { terminalClipboardKeyHandler } from "../lib/clipboard.js";
import WireShape from "./WireShape.vue";
import AgentRunIso from "./terminal/AgentRunIso.vue";
import AgentRunReview from "./terminal/AgentRunReview.vue";
import AgentDelegateForm from "./terminal/AgentDelegateForm.vue";
import AgentRunHistory from "./terminal/AgentRunHistory.vue";
import { useAgentRuns } from "../composables/useAgentRuns.js";

const props = defineProps<{ coreUrl: string; token: string; enabled: boolean; projects: Project[]; projectId: string; focusTerminalId: string }>();

const { runs: agentRuns, availableAgents, refresh: refreshRuns } = useAgentRuns();
const selectedRun = computed(() => agentRuns.value.find((run) => run.terminalId === selectedTerminalId.value));
const viewedRun = ref<AgentRun | null>(null);
const reviewRun = computed(() => (viewedRun.value ? agentRuns.value.find((run) => run.fullId === viewedRun.value?.fullId) ?? viewedRun.value : selectedRun.value));
const latestRun = computed(() => reviewRun.value ?? agentRuns.value[0]);
const terminals = ref<TerminalDescriptor[]>([]);
const selectedTerminalId = ref("");
const selectedProjectId = ref(props.projectId);
const selectedRepoId = ref("");
const repos = ref<ProjectRepo[]>([]);
const host = ref<HTMLElement | null>(null);
const error = ref("");
const connectionStatus = ref<MessageKey>("terminal.disconnected");
const loading = ref(false);
const selectedTerminal = computed(() => terminals.value.find((item) => item.id === selectedTerminalId.value));
const selectedProject = computed(() => props.projects.find((item) => item.id === selectedProjectId.value));

let terminal: Terminal | undefined;
let fit: FitAddon | undefined;
let socket: WebSocket | undefined;
let inputSubscription: { dispose: () => void } | undefined;
let resizeObserver: ResizeObserver | undefined;

function headers(hasBody: boolean): HeadersInit { return { ...(hasBody ? { "content-type": "application/json" } : {}), authorization: `Bearer ${props.token}` }; }

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`${props.coreUrl}${url}`, { ...init, headers: { ...headers(init?.body !== undefined), ...init?.headers } });
  if (!response.ok) {
    const body = await response.json().catch(() => ({})) as { message?: string };
    throw new Error(body.message ?? t("terminal.requestFailed", { status: response.status }));
  }
  return response.status === 204 ? undefined as T : response.json() as Promise<T>;
}

async function loadTerminals() {
  if (!props.enabled) { terminals.value = []; selectedTerminalId.value = ""; return; }
  loading.value = true;
  try {
    terminals.value = await request<TerminalDescriptor[]>("/v1/terminals");
    const preferred = props.focusTerminalId || selectedTerminalId.value;
    selectedTerminalId.value = terminals.value.some((item) => item.id === preferred) ? preferred : terminals.value.at(-1)?.id ?? "";
    error.value = "";
  } catch (cause) { error.value = cause instanceof Error ? cause.message : t("terminal.listFailed"); }
  finally { loading.value = false; }
}

async function loadRepos() {
  selectedRepoId.value = "";
  repos.value = [];
  if (!props.enabled || !selectedProjectId.value) return;
  try { repos.value = await request<ProjectRepo[]>(`/v1/projects/${encodeURIComponent(selectedProjectId.value)}/repos`); }
  catch { repos.value = []; }
}

async function createTerminal(kind: TerminalDescriptor["kind"]) {
  if (!props.enabled) return;
  loading.value = true;
  error.value = "";
  try {
    const created = await request<TerminalDescriptor>("/v1/terminals", { method: "POST", body: JSON.stringify({ kind, ...(selectedProjectId.value ? { projectId: selectedProjectId.value } : {}), ...(selectedProjectId.value && selectedRepoId.value ? { repoId: selectedRepoId.value } : {}) }) });
    terminals.value.push(created);
    selectedTerminalId.value = created.id;
  } catch (cause) { error.value = cause instanceof Error ? cause.message : t("terminal.startFailed"); }
  finally { loading.value = false; }
}

async function closeTerminal(item: TerminalDescriptor) {
  try {
    await request<void>(`/v1/terminals/${encodeURIComponent(item.id)}`, { method: "DELETE" });
    terminals.value = terminals.value.filter((candidate) => candidate.id !== item.id);
    if (selectedTerminalId.value === item.id) selectedTerminalId.value = terminals.value.at(-1)?.id ?? "";
  } catch (cause) { error.value = cause instanceof Error ? cause.message : t("terminal.stopFailed"); }
}

async function focusHandoff(terminalId: string) {
  await loadTerminals();
  selectedTerminalId.value = terminalId;
  await refreshRuns();
  viewedRun.value = null;
}

function teardownTerminal() {
  inputSubscription?.dispose();
  inputSubscription = undefined;
  resizeObserver?.disconnect();
  resizeObserver = undefined;
  socket?.close();
  socket = undefined;
  terminal?.dispose();
  terminal = undefined;
  fit = undefined;
}

function sendControl(message: Record<string, unknown>) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
}

async function attachTerminal(item: TerminalDescriptor | undefined) {
  teardownTerminal();
  if (!item || !host.value || !props.enabled) return;
  const instance = new Terminal({
    cursorBlink: true,
    fontFamily: "'Space Mono', 'SFMono-Regular', Consolas, monospace",
    fontSize: 12,
    scrollback: 2_000,
    theme: { background: "#161616", foreground: "#f0efed", cursor: "#f0efed", selectionBackground: "#45413f" }
  });
  const fitAddon = new FitAddon();
  instance.loadAddon(fitAddon);
  instance.attachCustomKeyEventHandler(terminalClipboardKeyHandler(instance));
  instance.open(host.value);
  terminal = instance;
  fit = fitAddon;
  await nextTick();
  fitAddon.fit();
  const wsUrl = `${props.coreUrl.replace(/^http/, "ws")}/v1/terminals/${encodeURIComponent(item.id)}/stream`;
  const connection = new WebSocket(wsUrl, [`lumard-token.${props.token}`]);
  socket = connection;
  connectionStatus.value = "terminal.connecting";
  connection.onopen = () => {
    connectionStatus.value = "terminal.connected";
    fitAddon.fit();
    sendControl({ type: "resize", cols: instance.cols, rows: instance.rows });
  };
  connection.onclose = () => { connectionStatus.value = "terminal.disconnected"; };
  connection.onerror = () => { connectionStatus.value = "terminal.connectionFailed"; };
  connection.onmessage = (event) => {
    const message = JSON.parse(event.data) as { type?: string; data?: string; message?: string };
    if (message.type === "output" && typeof message.data === "string") instance.write(message.data);
    if (message.type === "error") instance.write(`\r\n\x1b[31m${message.message ?? t("terminal.error")}\x1b[0m\r\n`);
  };
  inputSubscription = instance.onData((data) => sendControl({ type: "input", data }));
  resizeObserver = new ResizeObserver(() => {
    fitAddon.fit();
    sendControl({ type: "resize", cols: instance.cols, rows: instance.rows });
  });
  resizeObserver.observe(host.value);
  instance.focus();
}

watch(selectedTerminalId, () => { viewedRun.value = null; });
watch(selectedTerminal, (item) => { void nextTick(() => attachTerminal(item)); });
watch(() => props.focusTerminalId, (id) => {
  if (id && terminals.value.some((item) => item.id === id)) selectedTerminalId.value = id;
  else if (id && props.enabled) void loadTerminals();
});
watch(() => props.projectId, (id) => { if (id) selectedProjectId.value = id; });
watch(() => props.enabled, (enabled) => {
  if (enabled) void loadTerminals();
  else { teardownTerminal(); terminals.value = []; selectedTerminalId.value = ""; connectionStatus.value = "terminal.disabled"; }
});

watch(selectedProjectId, () => { void loadRepos(); });

onMounted(() => { void loadTerminals(); void loadRepos(); });
onUnmounted(() => teardownTerminal());
</script>

<template>
  <div class="section-heading terminal-heading">
    <label class="terminal-project-picker">{{ t("terminal.place") }}<select class="select" v-model="selectedProjectId" :disabled="!enabled"><option value="">{{ t("terminal.scratchpad") }}</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
    <label v-if="repos.length" class="terminal-project-picker">{{ t("git.repository") }}<select class="select" v-model="selectedRepoId" :disabled="!enabled"><option value="">{{ t("terminal.rootAllRepos") }}</option><option v-for="repo in repos" :key="repo.id" :value="repo.id">{{ repo.name }}</option></select></label>
  </div>

  <div v-if="!enabled" class="empty-panel page-empty"><Ele mood="curious" :size="56" /><strong>{{ t("terminal.localControlOff") }}</strong><span>{{ t("terminal.localControlHint") }}</span></div>
  <template v-else>
    <AgentDelegateForm :projects="projects" :project-id="selectedProjectId" :repos="repos" :repo-id="selectedRepoId" :agents="availableAgents" @started="refreshRuns" />
    <AgentRunIso v-if="latestRun" :run="latestRun" />
    <AgentRunHistory @view="viewedRun = $event" />
    <AgentRunReview v-if="reviewRun" :run="reviewRun" :available-agents="availableAgents" @changed="refreshRuns" @handed-off="focusHandoff" />
    <div class="terminal-toolbar">
      <div class="terminal-actions"><button class="panel-action primary-action" type="button" :disabled="loading" @click="createTerminal('shell')"><i class="icon-[lucide--plus]" /> {{ t("terminal.newShell") }}</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('claude')"><i class="icon-[lucide--code]" /> Claude Code</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('codex')"><i class="icon-[lucide--code]" /> Codex</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('opencode')"><i class="icon-[lucide--code]" /> OpenCode</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('agy')"><i class="icon-[lucide--code]" /> Antigravity</button></div>
      <span class="terminal-connection" :class="{ connected: connectionStatus === 'terminal.connected' }"><i class="icon-[lucide--circle]" />{{ t(connectionStatus) }}</span>
    </div>
    <p v-if="error" class="page-error">{{ error }}</p>
    <div v-if="terminals.length" class="terminal-tabs"><div v-for="item in terminals" :key="item.id" :class="['terminal-tab', { active: selectedTerminalId === item.id }] "><button type="button" class="terminal-tab-select" @click="selectedTerminalId = item.id"><span>{{ item.title }}</span><small>{{ projects.find((project) => project.id === item.projectId)?.name ?? 'Scratchpad' }}{{ item.running ? '' : t("terminal.endedSuffix") }}</small></button><button type="button" class="terminal-tab-close" :aria-label="t('terminal.endNamed', { title: item.title })" @click="closeTerminal(item)"><i class="icon-[lucide--x]" /></button></div></div>
    <div v-if="selectedTerminal" ref="host" class="terminal-host" :aria-label="t('terminal.interactive')" />
    <div v-else class="empty-panel page-empty terminal-empty"><Ele mood="curious" :size="56" /><strong>{{ t("terminal.none") }}</strong><span>{{ t("terminal.noneHint") }}</span></div>
  </template>
</template>

<style scoped>
.terminal-heading { align-items: center; justify-content: flex-start; flex-wrap: wrap; }
.terminal-project-picker { display: flex; align-items: center; gap: 9px; min-width: 0; color: var(--text-dim); }
.terminal-project-picker select { min-width: 0; }
.terminal-toolbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; margin: 24px 0 16px; }
.terminal-actions { display: flex; flex-wrap: wrap; gap: 10px; }
.terminal-connection { display: flex; align-items: center; gap: 7px; color: var(--text-dim); }
.terminal-connection i { font-size: 8px; }
.terminal-connection.connected { color: var(--ok); }
.terminal-tabs { display: flex; gap: 4px; overflow-x: auto; border-bottom: 1px solid var(--text); }
.terminal-tab { display: flex; min-width: 150px; align-items: center; border-radius: var(--r-xs) var(--r-xs) 0 0; color: var(--text-dim); }
.terminal-tab.active { color: var(--bg); background: var(--text); }
.terminal-tab-select { display: grid; min-width: 0; flex: 1; padding: 7px 12px; color: inherit; background: none; text-align: left; }
.terminal-tab-select span, .terminal-tab-select small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.terminal-tab-select span { font-weight: 500; }
.terminal-tab-select small { font-size: 14px; }
.terminal-tab-close { display: grid; place-items: center; width: 30px; height: 30px; margin-right: 5px; padding: 0; color: inherit; background: none; }
.terminal-host { width: 100%; height: min(64vh, 680px); min-height: 330px; padding: 13px; overflow: hidden; background: #161616; }
.terminal-host :deep(.xterm) { height: 100%; }
@media (max-width: 800px) { .terminal-host { min-height: 260px; } }
</style>
