<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { Confirmation, ContainerProcess, HostProcess, InfraContainer, InfraContainerAction } from "@lumard/contracts";
import { actionsFor, elapsedLabel, formatBytes, formatPercent, formatRate, pendingFor, pendingKillFor, pendingRemoveFor, useInfra, usagePercent } from "../../composables/useInfra.js";
import { clockLabel } from "../../composables/useToday.js";
import { uptimeLabel } from "../../composables/useSitrep.js";
import InfraGauge from "./InfraGauge.vue";
import InfraPanel from "./InfraPanel.vue";
import InfraSeries from "./InfraSeries.vue";
import SortHeader from "./SortHeader.vue";
import { compareBy, nextSort, type SortState } from "../../lib/sort.js";

const props = defineProps<{
  pendingConfirmations: Confirmation[];
  loadConfirmations: () => Promise<void>;
}>();

const emit = defineEmits<{ confirm: [id: string]; reject: [id: string]; review: [] }>();

const { snapshot, sources, activeSource, activeSourceId, activeHistory, casaosMissing, loading, error, load, requestAction, requestRemove, requestKill, loadHostProcesses, loadContainerProcesses, start, stop } = useInfra(props.loadConfirmations);

type Filter = "all" | "running" | "stopped";
const filter = ref<Filter>("all");

const actionLabels: Record<InfraContainerAction, string> = { start: "iniciar", stop: "parar", restart: "reiniciar" };
const filterLabels: Array<{ key: Filter; label: string }> = [
  { key: "all", label: "todos" },
  { key: "running", label: "rodando" },
  { key: "stopped", label: "parados" }
];

const host = computed(() => activeSource.value?.host ?? null);
const containers = computed(() => activeSource.value?.containers ?? []);
const runningCount = computed(() => containers.value.filter((item) => item.state === "running").length);
const stoppedCount = computed(() => containers.value.length - runningCount.value);
const counts = computed<Record<Filter, number>>(() => ({ all: containers.value.length, running: runningCount.value, stopped: stoppedCount.value }));

type ContainerKey = "name" | "state" | "cpu" | "memory" | "status";
const containerSort = ref<SortState<ContainerKey>>({ key: "state", dir: "desc" });
const containerQuery = ref("");

function sortContainers(key: ContainerKey) {
  containerSort.value = nextSort(containerSort.value, key, key === "cpu" || key === "memory" ? "desc" : "asc");
}

const containerValues: Record<ContainerKey, (item: InfraContainer) => string | number | null> = {
  name: (item) => item.name.toLowerCase(),
  state: (item) => item.state,
  cpu: (item) => item.cpuPercent,
  memory: (item) => item.memoryBytes,
  status: (item) => item.status
};

const visibleContainers = computed(() => {
  const query = containerQuery.value.trim().toLowerCase();
  return containers.value
    .filter((item) => filter.value === "all" || (filter.value === "running" ? item.state === "running" : item.state !== "running"))
    .filter((item) => !query || [item.name, item.image, item.status, ...item.ports].some((text) => text.toLowerCase().includes(query)))
    .sort(compareBy(containerSort.value.dir, containerValues[containerSort.value.key]));
});

type ProcessKey = "pid" | "name" | "cpu" | "memory" | "elapsed" | "command";
const processOrder = ref<SortState<ProcessKey>>({ key: "cpu", dir: "desc" });

function sortProcesses(key: ProcessKey) {
  processOrder.value = nextSort(processOrder.value, key, key === "name" || key === "command" ? "asc" : "desc");
}

const processValues: Record<ProcessKey, (item: HostProcess) => string | number | null> = {
  pid: (item) => item.pid,
  name: (item) => item.name.toLowerCase(),
  cpu: (item) => Number.parseFloat(item.cpuPercent),
  memory: (item) => Number.parseFloat(item.memoryPercent),
  elapsed: (item) => item.elapsedSeconds,
  command: (item) => item.command.toLowerCase()
};

const sortedHostProcesses = computed(() => [...hostProcesses.value].sort(compareBy(processOrder.value.dir, processValues[processOrder.value.key])));

const memoryPercent = computed(() => usagePercent(host.value?.memoryUsedBytes ?? null, host.value?.memoryTotalBytes ?? null));
const diskPercent = computed(() => usagePercent(host.value?.diskUsedBytes ?? null, host.value?.diskTotalBytes ?? null));
const lastSample = computed(() => activeHistory.value.at(-1) ?? null);
const updatedAt = computed(() => (snapshot.value ? clockLabel(snapshot.value.generatedAt) : "—"));

const cpuSeries = computed(() => activeHistory.value.map((sample) => sample.cpu));
const rxSeries = computed(() => activeHistory.value.map((sample) => sample.rxRate));
const txSeries = computed(() => activeHistory.value.map((sample) => sample.txRate));

function pendingOf(container: InfraContainer) {
  return activeSource.value ? pendingFor(props.pendingConfirmations, container, activeSource.value.label) : undefined;
}

function ask(container: InfraContainer, action: InfraContainerAction) {
  if (activeSource.value) void requestAction(activeSource.value, container, action);
}

function pendingRemoval(container: InfraContainer) {
  return activeSource.value ? pendingRemoveFor(props.pendingConfirmations, container, activeSource.value.label) : undefined;
}

async function askRemove(container: InfraContainer) {
  if (!activeSource.value) return;
  await requestRemove(activeSource.value, container);
  emit("review");
}

const openProcesses = ref<string | null>(null);
const containerProcesses = ref<ContainerProcess[]>([]);
const containerProcessesError = ref("");

async function toggleContainerProcesses(container: InfraContainer) {
  if (openProcesses.value === container.id) { openProcesses.value = null; return; }
  if (!activeSource.value) return;
  openProcesses.value = container.id;
  containerProcesses.value = [];
  containerProcessesError.value = "";
  try {
    containerProcesses.value = await loadContainerProcesses(activeSource.value, container);
  } catch (failure: unknown) {
    containerProcessesError.value = failure instanceof Error ? failure.message : "Não consegui listar os processos.";
  }
}

const hostProcesses = ref<HostProcess[]>([]);
const processFilter = ref("");
const processesError = ref("");
let processTimer: number | undefined;

async function refreshHostProcesses() {
  try {
    hostProcesses.value = await loadHostProcesses("cpu", processFilter.value);
    processesError.value = "";
  } catch (failure: unknown) {
    processesError.value = failure instanceof Error ? failure.message : "Não consegui listar os processos.";
  }
}

async function askKill(process: HostProcess) {
  await requestKill(process);
  emit("review");
}

function pendingKill(process: HostProcess) {
  return pendingKillFor(props.pendingConfirmations, process);
}

function memoryLabel(container: InfraContainer): string {
  return container.memoryBytes === null ? "—" : formatBytes(container.memoryBytes);
}

function cpuLabel(container: InfraContainer): string {
  return container.cpuPercent === null ? "—" : formatPercent(container.cpuPercent);
}

onMounted(() => {
  start();
  void refreshHostProcesses();
  processTimer = window.setInterval(() => { if (!document.hidden) void refreshHostProcesses(); }, 6_000);
});
onUnmounted(() => {
  stop();
  if (processTimer !== undefined) window.clearInterval(processTimer);
});
</script>

<template>
  <div class="infra">
    <header class="infra-head">
      <div class="infra-title">
        <h1><i class="fa-solid fa-server h-icon" aria-hidden="true" />Infra</h1>
        <p>telemetria ao vivo · leitura a cada 5 s</p>
      </div>
      <div class="infra-tools">
        <div v-if="sources.length" class="infra-sources" role="tablist" aria-label="Fontes de infraestrutura">
          <button
            v-for="source in sources"
            :key="source.id"
            type="button"
            role="tab"
            :aria-selected="activeSource?.id === source.id"
            :class="['infra-source', { active: activeSource?.id === source.id }]"
            @click="activeSourceId = source.id"
          >
            <span :class="['infra-dot', { live: source.online }]" aria-hidden="true" />
            {{ source.label }}
          </button>
        </div>
        <time class="infra-stamp">{{ updatedAt }}</time>
        <button type="button" class="log-link" :disabled="loading" @click="load">atualizar</button>
      </div>
    </header>

    <p v-if="error" class="log-error" role="status">{{ error }}</p>

    <p v-if="!snapshot && !error" class="log-quiet">Lendo a infraestrutura…</p>

    <div v-else-if="activeSource && !activeSource.online" class="infra-offline" role="status">
      <strong>Sem sinal</strong>
      <p>{{ activeSource.label }}: {{ activeSource.error ?? "sem resposta." }}</p>
    </div>

    <div v-else-if="activeSource" class="infra-grid">
      <div class="infra-column">
        <InfraPanel title="Carga" :meta="activeSource.label">
          <div v-if="host" class="infra-gauges">
            <InfraGauge label="CPU" :percent="host.cpuPercent" :detail="host.temperatureCelsius !== null ? `${Math.round(host.temperatureCelsius)}°C` : 'carga'" />
            <InfraGauge label="Memória" :percent="memoryPercent" :detail="`${formatBytes(host.memoryUsedBytes)} de ${formatBytes(host.memoryTotalBytes)}`" />
            <InfraGauge
              label="Disco"
              :percent="diskPercent"
              :detail="host.diskUsedBytes !== null && host.diskTotalBytes !== null ? `${formatBytes(host.diskUsedBytes)} de ${formatBytes(host.diskTotalBytes)}` : 'sem leitura'"
            />
          </div>
          <dl v-if="host" class="infra-facts">
            <div><dt>rede ↓</dt><dd>{{ formatRate(lastSample?.rxRate ?? null) }}</dd></div>
            <div><dt>rede ↑</dt><dd>{{ formatRate(lastSample?.txRate ?? null) }}</dd></div>
            <div v-if="host.uptimeSeconds !== null"><dt>ligado há</dt><dd>{{ uptimeLabel(host.uptimeSeconds) }}</dd></div>
            <div><dt>containers</dt><dd>{{ runningCount }} de {{ containers.length }} rodando</dd></div>
          </dl>
        </InfraPanel>

        <InfraPanel title="Tendência" meta="últimos 5 min">
          <div class="infra-series">
            <InfraSeries label="CPU" :format="formatPercent" :max="100" :values="cpuSeries" />
            <InfraSeries label="Rede ↓" :format="formatRate" :values="rxSeries" />
            <InfraSeries label="Rede ↑" :format="formatRate" :values="txSeries" />
          </div>
        </InfraPanel>
      </div>

      <div class="infra-column">
      <InfraPanel title="Processos da máquina" :meta="`${hostProcesses.length} exibidos · seu usuário`">
        <div class="infra-filters">
          <input v-model="processFilter" class="infra-search" type="search" placeholder="filtrar por nome…" aria-label="Filtrar processos" @input="refreshHostProcesses" />
        </div>
        <p v-if="processesError" class="log-error">{{ processesError }}</p>
        <div class="infra-procs">
          <table v-if="hostProcesses.length">
            <thead>
              <tr>
                <SortHeader label="PID" :active="processOrder.key === 'pid'" :dir="processOrder.dir" @sort="sortProcesses('pid')" />
                <SortHeader label="nome" :active="processOrder.key === 'name'" :dir="processOrder.dir" @sort="sortProcesses('name')" />
                <SortHeader label="CPU" :active="processOrder.key === 'cpu'" :dir="processOrder.dir" @sort="sortProcesses('cpu')" />
                <SortHeader label="mem" :active="processOrder.key === 'memory'" :dir="processOrder.dir" @sort="sortProcesses('memory')" />
                <SortHeader label="tempo" :active="processOrder.key === 'elapsed'" :dir="processOrder.dir" @sort="sortProcesses('elapsed')" />
                <SortHeader label="comando" :active="processOrder.key === 'command'" :dir="processOrder.dir" @sort="sortProcesses('command')" />
                <th />
              </tr>
            </thead>
            <tbody>
              <tr v-for="proc in sortedHostProcesses" :key="proc.pid">
                <td>{{ proc.pid }}</td><td>{{ proc.name }}</td><td>{{ proc.cpuPercent }}%</td><td>{{ proc.memoryPercent }}%</td><td>{{ elapsedLabel(proc.elapsedSeconds) }}</td>
                <td class="infra-cmd" :title="proc.command">{{ proc.command }}</td>
                <td class="infra-proc-act">
                  <template v-if="pendingKill(proc)"><button type="button" class="log-go" @click="emit('review')">Revisar</button><button type="button" class="log-nogo" @click="emit('reject', pendingKill(proc)!.id)">NO-GO</button></template>
                  <button v-else type="button" class="infra-act infra-danger" @click="askKill(proc)">encerrar</button>
                </td>
              </tr>
            </tbody>
          </table>
          <p v-else class="log-quiet">Nenhum processo.</p>
        </div>
      </InfraPanel>

      <InfraPanel title="Containers" :meta="`${runningCount} rodando · ${stoppedCount} parados`">
        <div class="infra-filters" role="group" aria-label="Filtrar containers">
          <button v-for="item in filterLabels" :key="item.key" type="button" :class="['infra-chip', { active: filter === item.key }]" :aria-pressed="filter === item.key" @click="filter = item.key">
            {{ item.label }} <small>{{ counts[item.key] }}</small>
          </button>
          <input v-model="containerQuery" class="infra-search" type="search" placeholder="filtrar por nome, imagem, porta…" aria-label="Filtrar containers" />
        </div>

        <div v-if="visibleContainers.length" class="infra-procs infra-containers">
          <table>
            <thead>
              <tr>
                <SortHeader label="container" :active="containerSort.key === 'name'" :dir="containerSort.dir" @sort="sortContainers('name')" />
                <SortHeader label="estado" :active="containerSort.key === 'state'" :dir="containerSort.dir" @sort="sortContainers('state')" />
                <SortHeader label="CPU" :active="containerSort.key === 'cpu'" :dir="containerSort.dir" @sort="sortContainers('cpu')" />
                <SortHeader label="memória" :active="containerSort.key === 'memory'" :dir="containerSort.dir" @sort="sortContainers('memory')" />
                <SortHeader label="status · portas" :active="containerSort.key === 'status'" :dir="containerSort.dir" @sort="sortContainers('status')" />
                <th />
              </tr>
            </thead>
            <tbody>
              <template v-for="container in visibleContainers" :key="container.id">
                <tr>
                  <td>
                    <div class="infra-name"><strong>{{ container.name }}</strong><small>{{ container.image }}</small></div>
                  </td>
                  <td><span class="infra-state-cell"><span :class="['infra-state', container.state]" role="img" :aria-label="container.state" />{{ container.state }}</span></td>
                  <td class="infra-metric">{{ cpuLabel(container) }}</td>
                  <td class="infra-metric">{{ memoryLabel(container) }}</td>
                  <td class="infra-cmd" :title="container.status">{{ container.status }}<template v-if="container.ports.length"> · {{ container.ports.join(" · ") }}</template></td>
                  <td class="infra-proc-act">
                    <template v-if="pendingOf(container)">
                      <span class="infra-awaiting">aguardando GO</span>
                      <button type="button" class="log-go" @click="emit('confirm', pendingOf(container)!.id)">GO</button>
                      <button type="button" class="log-nogo" @click="emit('reject', pendingOf(container)!.id)">NO-GO</button>
                    </template>
                    <template v-else-if="pendingRemoval(container)">
                      <span class="infra-awaiting">exclusão aguarda você</span>
                      <button type="button" class="log-go" @click="emit('review')">Revisar</button>
                      <button type="button" class="log-nogo" @click="emit('reject', pendingRemoval(container)!.id)">NO-GO</button>
                    </template>
                    <template v-else>
                      <button v-if="container.state === 'running'" type="button" class="infra-act" @click="toggleContainerProcesses(container)">{{ openProcesses === container.id ? "ocultar" : "processos" }}</button>
                      <button v-for="action in actionsFor(container)" :key="action" type="button" class="infra-act" @click="ask(container, action)">{{ actionLabels[action] }}</button>
                      <button v-if="container.controllable && container.state !== 'running'" type="button" class="infra-act infra-danger" @click="askRemove(container)">excluir</button>
                      <span v-if="!container.controllable" class="infra-readonly">só leitura</span>
                    </template>
                  </td>
                </tr>
                <tr v-if="openProcesses === container.id" class="infra-subrow">
                  <td colspan="6">
                    <p v-if="containerProcessesError" class="log-error">{{ containerProcessesError }}</p>
                    <p v-else-if="!containerProcesses.length" class="log-quiet">Lendo processos…</p>
                    <table v-else class="infra-subtable">
                      <thead><tr><th>PID</th><th>usuário</th><th>CPU</th><th>mem</th><th>tempo</th><th>comando</th></tr></thead>
                      <tbody><tr v-for="proc in containerProcesses" :key="proc.pid"><td>{{ proc.pid }}</td><td>{{ proc.user }}</td><td>{{ proc.cpuPercent }}%</td><td>{{ proc.memoryPercent }}%</td><td>{{ proc.elapsed }}</td><td class="infra-cmd" :title="proc.command">{{ proc.command }}</td></tr></tbody>
                    </table>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
        <p v-else class="log-quiet">Nenhum container neste filtro.</p>
      </InfraPanel>
      </div>
    </div>

    <p v-if="casaosMissing" class="infra-hint">CasaOS fora da lista: defina CASAOS_BASE_URL, CASAOS_USERNAME e CASAOS_PASSWORD no .env para incluir o servidor.</p>
  </div>
</template>

<style scoped>
.infra {
  display: grid;
  align-content: start;
  gap: 18px;
  min-height: 100%;
  margin: -28px -42px -36px;
  padding: 28px 42px 36px;
  background-image:
    linear-gradient(var(--rule) 1px, transparent 1px),
    linear-gradient(90deg, var(--rule) 1px, transparent 1px);
  background-size: 44px 44px;
  background-position: -1px -1px;
}

.infra-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 14px 28px;
}

.infra-title h1 {
  margin: 0;
  font-family: var(--font-display);
  font-size: 44px;
  font-weight: 500;
  line-height: 1;
  letter-spacing: -0.035em;
}

.infra-title p {
  margin: 8px 0 0;
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
}

.infra-tools {
  display: flex;
  align-items: center;
  gap: 18px;
}

.infra-sources {
  display: flex;
  gap: 4px;
}

.infra-source {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 7px 12px;
  border: 1px solid var(--hairline);
  border-radius: var(--r-xs);
  background: var(--surface-0);
  color: var(--text-dim);
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.12s var(--ease), color 0.12s var(--ease);
}

.infra-source:hover {
  color: var(--text);
}

.infra-source.active {
  border-color: var(--accent);
  color: var(--text);
}

.infra-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px var(--stone);
}

.infra-dot.live {
  background: var(--accent);
  box-shadow: none;
}

.infra-stamp {
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.infra-grid {
  display: grid;
  grid-template-columns: minmax(300px, 380px) minmax(0, 1fr);
  gap: 18px;
  align-items: start;
}

.infra-column {
  display: grid;
  gap: 18px;
}

.infra-gauges {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px;
}

.infra-facts {
  display: grid;
  margin: 16px 0 0;
}

.infra-facts div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 0;
  border-top: 1px solid var(--rule);
  font-size: 13px;
}

.infra-facts dt {
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}

.infra-facts dd {
  margin: 0;
  font-variant-numeric: tabular-nums;
}

.infra-series {
  display: grid;
  gap: 16px;
}

.infra-filters {
  display: flex;
  gap: 6px;
  margin-bottom: 10px;
}

.infra-chip {
  padding: 4px 10px;
  border: 1px solid var(--hairline);
  border-radius: var(--r-xs);
  background: transparent;
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  cursor: pointer;
  transition: border-color 0.12s var(--ease), color 0.12s var(--ease);
}

.infra-chip small {
  color: var(--text-faint);
  font-size: 11px;
}

.infra-chip:hover {
  color: var(--text);
}

.infra-chip.active {
  border-color: var(--accent);
  color: var(--text);
}

.infra-rows {
  display: grid;
  margin: 0;
  padding: 0;
  list-style: none;
}

.infra-row {
  display: grid;
  grid-template-columns: 14px minmax(0, 1fr) 62px 76px auto;
  grid-template-areas:
    "state name cpu mem actions"
    ".     status status status status";
  column-gap: 14px;
  align-items: center;
  padding: 11px 0;
  border-top: 1px solid var(--rule);
}

.infra-state {
  grid-area: state;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px var(--stone);
}

.infra-state.running {
  background: var(--accent);
  box-shadow: 0 0 0 3px var(--orange-dim);
}

.infra-state.restarting,
.infra-state.paused {
  background: var(--stone);
  box-shadow: none;
}

.infra-name {
  grid-area: name;
  display: grid;
  min-width: 0;
}

.infra-name strong {
  overflow: hidden;
  font-size: 14px;
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.infra-name small {
  overflow: hidden;
  color: var(--text-faint);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.infra-metric {
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  text-align: right;
}

.infra-cpu {
  grid-area: cpu;
}

.infra-mem {
  grid-area: mem;
}

.infra-actions {
  grid-area: actions;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 6px;
  min-width: 150px;
}

.infra-act {
  padding: 4px 9px;
  border: 1px solid var(--hairline-strong);
  border-radius: var(--r-xs);
  background: transparent;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  cursor: pointer;
  transition: border-color 0.12s var(--ease);
}

.infra-act:hover {
  border-color: var(--accent);
}

.infra-danger:hover { border-color: #e06c6c; color: #e06c6c; }

.infra-procs { overflow-x: auto; max-height: 340px; overflow-y: auto; }
.infra-containers { max-height: 640px; }
.infra-containers td { vertical-align: middle; }
.infra-state-cell { display: inline-flex; align-items: center; gap: 8px; }
.infra-subrow > td { padding: 0 0 8px 16px; border-top: 0; }
.infra-subtable { width: 100%; }
.infra-procs thead th { position: sticky; top: 0; z-index: 1; background: var(--surface-1, var(--bg)); }
.infra-procs table { width: 100%; border-collapse: collapse; font-family: var(--font-mono); font-size: 11px; }
.infra-procs th, .infra-procs td { padding: 4px 8px; border-top: 1px solid var(--rule); text-align: left; white-space: nowrap; }
.infra-procs th { color: var(--text-faint); font-weight: 400; }
.infra-cmd { max-width: 360px; overflow: hidden; text-overflow: ellipsis; color: var(--text-dim); }
.infra-proc-act { display: flex; gap: 6px; justify-content: flex-end; }
.infra-search { min-width: 0; margin-left: auto; padding: 4px 8px; border: 1px solid var(--hairline); border-radius: var(--r-xs); color: var(--text); background: transparent; font-size: 11px; }

.infra-awaiting,
.infra-readonly {
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 11px;
}

.infra-awaiting {
  color: var(--accent-soft);
}

.infra-status {
  grid-area: status;
  overflow: hidden;
  color: var(--text-faint);
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.infra-offline {
  display: grid;
  gap: 6px;
  padding: 28px;
  border: 1px solid var(--hairline-strong);
  border-radius: var(--r-xs);
  background: var(--surface-0);
}

.infra-offline strong {
  color: var(--danger);
  font-family: var(--font-display);
  font-size: 28px;
  font-weight: 500;
}

.infra-offline p {
  margin: 0;
  color: var(--text-dim);
}

.infra-hint {
  margin: 0;
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 11px;
}

@media (max-width: 1180px) {
  .infra-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
