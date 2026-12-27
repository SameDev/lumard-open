<script setup lang="ts">
import EnaMask from "./voice/EnaMask.vue";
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
const connectionStatus = ref("Desconectado");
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
    throw new Error(body.message ?? `Falha na solicitação (${response.status}).`);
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
  } catch (cause) { error.value = cause instanceof Error ? cause.message : "Não foi possível carregar os terminais."; }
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
  } catch (cause) { error.value = cause instanceof Error ? cause.message : "Não foi possível iniciar o terminal."; }
  finally { loading.value = false; }
}

async function closeTerminal(item: TerminalDescriptor) {
  try {
    await request<void>(`/v1/terminals/${encodeURIComponent(item.id)}`, { method: "DELETE" });
    terminals.value = terminals.value.filter((candidate) => candidate.id !== item.id);
    if (selectedTerminalId.value === item.id) selectedTerminalId.value = terminals.value.at(-1)?.id ?? "";
  } catch (cause) { error.value = cause instanceof Error ? cause.message : "Não foi possível encerrar o terminal."; }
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
    theme: { background: "#07080a", foreground: "#e7e2d9", cursor: "#db582a", selectionBackground: "#3a2313" }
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
  connectionStatus.value = "Conectando…";
  connection.onopen = () => {
    connectionStatus.value = "Conectado";
    fitAddon.fit();
    sendControl({ type: "resize", cols: instance.cols, rows: instance.rows });
  };
  connection.onclose = () => { connectionStatus.value = "Desconectado"; };
  connection.onerror = () => { connectionStatus.value = "Falha na conexão"; };
  connection.onmessage = (event) => {
    const message = JSON.parse(event.data) as { type?: string; data?: string; message?: string };
    if (message.type === "output" && typeof message.data === "string") instance.write(message.data);
    if (message.type === "error") instance.write(`\r\n\x1b[31m${message.message ?? "Erro no terminal."}\x1b[0m\r\n`);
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
  else { teardownTerminal(); terminals.value = []; selectedTerminalId.value = ""; connectionStatus.value = "Desativado"; }
});

watch(selectedProjectId, () => { void loadRepos(); });

onMounted(() => { void loadTerminals(); void loadRepos(); });
onUnmounted(() => teardownTerminal());
</script>

<template>
  <div class="section-heading terminal-heading">
    <div><h1><i class="fa-solid fa-terminal h-icon" aria-hidden="true" />Terminal</h1><p>Shells e CLIs locais, executados neste computador.</p></div>
    <label class="terminal-project-picker">Local<select class="select select-bordered select-sm" v-model="selectedProjectId" :disabled="!enabled"><option value="">Scratchpad do Lumard</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
    <label v-if="repos.length" class="terminal-project-picker">Repositório<select class="select select-bordered select-sm" v-model="selectedRepoId" :disabled="!enabled"><option value="">Raiz (todos os repos)</option><option v-for="repo in repos" :key="repo.id" :value="repo.id">{{ repo.name }}</option></select></label>
  </div>

  <div v-if="!enabled" class="empty-panel page-empty"><EnaMask stage="curious" :size="56" /><strong>Controle local desativado</strong><span>Ative em Configurações para abrir shells e agentes locais.</span></div>
  <template v-else>
    <AgentDelegateForm :projects="projects" :project-id="selectedProjectId" :repos="repos" :repo-id="selectedRepoId" :agents="availableAgents" @started="refreshRuns" />
    <AgentRunIso v-if="latestRun" :run="latestRun" />
    <AgentRunHistory @view="viewedRun = $event" />
    <AgentRunReview v-if="reviewRun" :run="reviewRun" :available-agents="availableAgents" @changed="refreshRuns" @handed-off="focusHandoff" />
    <div class="terminal-toolbar">
      <div class="terminal-actions"><button class="panel-action primary-action" type="button" :disabled="loading" @click="createTerminal('shell')"><i class="fa-solid fa-plus" /> Novo shell</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('claude')"><i class="fa-solid fa-code" /> Claude Code</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('codex')"><i class="fa-solid fa-code" /> Codex</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('opencode')"><i class="fa-solid fa-code" /> OpenCode</button><button class="panel-action" type="button" :disabled="loading" @click="createTerminal('agy')"><i class="fa-solid fa-code" /> Antigravity</button></div>
      <span class="terminal-connection" :class="{ connected: connectionStatus === 'Conectado' }"><i class="fa-solid fa-circle" />{{ connectionStatus }}</span>
    </div>
    <p v-if="error" class="page-error">{{ error }}</p>
    <div v-if="terminals.length" class="terminal-tabs"><div v-for="item in terminals" :key="item.id" :class="['terminal-tab', { active: selectedTerminalId === item.id }] "><button type="button" class="terminal-tab-select" @click="selectedTerminalId = item.id"><span>{{ item.title }}</span><small>{{ projects.find((project) => project.id === item.projectId)?.name ?? 'Scratchpad' }}{{ item.running ? '' : ' · encerrado' }}</small></button><button type="button" class="terminal-tab-close" :aria-label="`Encerrar ${item.title}`" @click="closeTerminal(item)"><i class="fa-solid fa-xmark" /></button></div></div>
    <div v-if="selectedTerminal" ref="host" class="terminal-host" aria-label="Terminal interativo" />
    <div v-else class="empty-panel page-empty terminal-empty"><EnaMask stage="curious" :size="56" /><strong>Nenhum terminal aberto</strong><span>Abra uma CLI no scratchpad ou em um projeto.</span></div>
  </template>
</template>

<style scoped>
.terminal-heading { align-items: flex-end; }
.terminal-heading h1 { margin: 0 0 8px; color: var(--text); font-size: 21px; font-weight: 500; letter-spacing: -.03em; }
.terminal-heading p { margin: 0; color: var(--text-dim); font-size: 11px; }
.terminal-project-picker { display: flex; min-width: 190px; flex-direction: column; gap: 6px; color: var(--text-dim); font-family: var(--font-mono); font-size: 9px; text-transform: uppercase; letter-spacing: .1em; }
.terminal-project-picker select { color: var(--text); background-color: var(--surface-2); }
.terminal-toolbar { display: flex; align-items: center; justify-content: space-between; gap: 14px; margin: 20px 0 12px; }
.terminal-actions { display: flex; flex-wrap: wrap; gap: 7px; }
.terminal-connection { display: flex; align-items: center; gap: 6px; color: var(--text-faint); font-family: var(--font-mono); font-size: 9px; }
.terminal-connection i { font-size: 6px; }
.terminal-connection.connected { color: var(--ok); }
.terminal-tabs { display: flex; gap: 3px; overflow-x: auto; border-bottom: 1px solid var(--hairline); }
.terminal-tab { display: flex; min-width: 126px; align-items: stretch; border-bottom: 2px solid transparent; color: var(--text-dim); background: transparent; }
.terminal-tab.active { border-bottom-color: var(--accent); color: var(--text); background: var(--surface-1); }
.terminal-tab-select { display: grid; min-width: 0; flex: 1; gap: 3px; padding: 8px 10px; border: 0; color: inherit; background: transparent; cursor: pointer; text-align: left; }
.terminal-tab-select span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-mono); font-size: 10px; }
.terminal-tab-select small { overflow: hidden; color: var(--text-faint); text-overflow: ellipsis; white-space: nowrap; font-size: 8px; }
.terminal-tab-close { align-self: center; margin-right: 5px; padding: 5px; border: 0; color: var(--text-dim); background: transparent; cursor: pointer; }
.terminal-tab-close:hover { color: var(--accent-soft); }
.terminal-host { width: 100%; height: min(64vh, 680px); min-height: 330px; padding: 13px; overflow: hidden; border: 1px solid var(--hairline); border-top: 0; border-radius: 0 0 var(--r-sm) var(--r-sm); background: var(--bg); }
.terminal-host :deep(.xterm) { height: 100%; }
.terminal-empty { min-height: 280px; }
@media (max-width: 800px) { .terminal-heading, .terminal-toolbar { align-items: flex-start; flex-direction: column; }.terminal-project-picker { width: 100%; }.terminal-host { min-height: 260px; } }
</style>
