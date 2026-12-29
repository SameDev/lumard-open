<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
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

const actionLabels: Record<InfraContainerAction, MessageKey> = { start: "infra.start", stop: "common.stop", restart: "infra.restart" };
const stateLabels: Record<InfraContainer["state"], MessageKey> = { running: "infra.running", stopped: "infra.stopped", paused: "infra.paused", restarting: "infra.restarting", unknown: "infra.unknown" };
const filterLabels: Array<{ key: Filter; label: MessageKey }> = [
  { key: "all", label: "infra.filterAll" },
  { key: "running", label: "infra.running" },
  { key: "stopped", label: "infra.filterStopped" }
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
    containerProcessesError.value = failure instanceof Error ? failure.message : t("infra.processesFailed");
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
    processesError.value = failure instanceof Error ? failure.message : t("infra.processesFailed");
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
        <p>{{ t("infra.interval") }}</p>
      </div>
      <div class="infra-tools">
        <div v-if="sources.length" class="infra-sources" role="tablist" :aria-label="t('infra.sources')">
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
        <button type="button" class="action-link" :disabled="loading" @click="load">{{ t("common.refresh") }}</button>
      </div>
    </header>

    <p v-if="error" class="log-error" role="status">{{ error }}</p>

    <p v-if="!snapshot && !error" class="log-quiet">{{ t("infra.reading") }}</p>

    <div v-else-if="activeSource && !activeSource.online" class="infra-offline" role="status">
      <strong>{{ t("infra.noSignal") }}</strong>
      <p>{{ activeSource.label }}: {{ activeSource.error ?? t("infra.noResponse") }}</p>
    </div>

    <div v-else-if="activeSource" class="infra-grid">
      <div class="infra-column">
        <InfraPanel :title="t('infra.load')" :meta="activeSource.label">
          <div v-if="host" class="infra-gauges">
            <InfraGauge label="CPU" :percent="host.cpuPercent" :detail="host.temperatureCelsius !== null ? `${Math.round(host.temperatureCelsius)}°C` : t('infra.loadLower')" />
            <InfraGauge :label="t('infra.memory')" :percent="memoryPercent" :detail="t('infra.amountOf', { used: formatBytes(host.memoryUsedBytes), total: formatBytes(host.memoryTotalBytes) })" />
            <InfraGauge
              :label="t('infra.disk')"
              :percent="diskPercent"
              :detail="host.diskUsedBytes !== null && host.diskTotalBytes !== null ? t('infra.amountOf', { used: formatBytes(host.diskUsedBytes), total: formatBytes(host.diskTotalBytes) }) : t('infra.noReading')"
            />
          </div>
          <dl v-if="host" class="infra-facts">
            <div><dt>{{ t("infra.networkDown") }}</dt><dd>{{ formatRate(lastSample?.rxRate ?? null) }}</dd></div>
            <div><dt>{{ t("infra.networkUp") }}</dt><dd>{{ formatRate(lastSample?.txRate ?? null) }}</dd></div>
            <div v-if="host.uptimeSeconds !== null"><dt>{{ t("infra.uptime") }}</dt><dd>{{ uptimeLabel(host.uptimeSeconds) }}</dd></div>
            <div><dt>Containers</dt><dd>{{ t("infra.runningOf", { running: runningCount, total: containers.length }) }}</dd></div>
          </dl>
        </InfraPanel>

        <InfraPanel :title="t('infra.trend')" :meta="t('infra.last5Minutes')">
          <div class="infra-series">
            <InfraSeries label="CPU" :format="formatPercent" :max="100" :values="cpuSeries" />
            <InfraSeries :label="t('infra.networkDown')" :format="formatRate" :values="rxSeries" />
            <InfraSeries :label="t('infra.networkUp')" :format="formatRate" :values="txSeries" />
          </div>
        </InfraPanel>
      </div>

      <div class="infra-column">
      <InfraPanel :title="t('infra.hostProcesses')" :meta="t('infra.fromYourUser', { count: hostProcesses.length })">
        <div class="infra-filters">
          <input v-model="processFilter" class="infra-search" type="search" :placeholder="t('infra.filterByName')" :aria-label="t('infra.filterProcesses')" @input="refreshHostProcesses" />
        </div>
        <p v-if="processesError" class="log-error">{{ processesError }}</p>
        <div class="infra-procs">
          <table v-if="hostProcesses.length">
            <thead>
              <tr>
                <SortHeader label="PID" :active="processOrder.key === 'pid'" :dir="processOrder.dir" @sort="sortProcesses('pid')" />
                <SortHeader :label="t('infra.name')" :active="processOrder.key === 'name'" :dir="processOrder.dir" @sort="sortProcesses('name')" />
                <SortHeader label="CPU" :active="processOrder.key === 'cpu'" :dir="processOrder.dir" @sort="sortProcesses('cpu')" />
                <SortHeader :label="t('infra.memoryShort')" :active="processOrder.key === 'memory'" :dir="processOrder.dir" @sort="sortProcesses('memory')" />
                <SortHeader :label="t('infra.time')" :active="processOrder.key === 'elapsed'" :dir="processOrder.dir" @sort="sortProcesses('elapsed')" />
                <SortHeader :label="t('infra.command')" :active="processOrder.key === 'command'" :dir="processOrder.dir" @sort="sortProcesses('command')" />
                <th />
              </tr>
            </thead>
            <tbody>
              <tr v-for="proc in sortedHostProcesses" :key="proc.pid">
                <td>{{ proc.pid }}</td><td>{{ proc.name }}</td><td>{{ proc.cpuPercent }}%</td><td>{{ proc.memoryPercent }}%</td><td>{{ elapsedLabel(proc.elapsedSeconds) }}</td>
                <td class="infra-cmd" :title="proc.command">{{ proc.command }}</td>
                <td class="infra-proc-act">
                  <template v-if="pendingKill(proc)"><button type="button" class="action-primary" @click="emit('review')">{{ t("agents.reviewAction") }}</button><button type="button" class="action-secondary" @click="emit('reject', pendingKill(proc)!.id)">{{ t("common.reject") }}</button></template>
                  <button v-else type="button" class="infra-act infra-danger" @click="askKill(proc)">{{ t("infra.killProcess") }}</button>
                </td>
              </tr>
            </tbody>
          </table>
          <p v-else class="log-quiet">{{ t("infra.noProcesses") }}</p>
        </div>
      </InfraPanel>

      <InfraPanel title="Containers" :meta="t('infra.containersMeta', { running: runningCount, stopped: stoppedCount, stoppedLabel: stoppedCount === 1 ? t('infra.stoppedOne') : t('infra.stoppedMany') })">
        <div class="infra-filters" role="group" :aria-label="t('infra.filterContainers')">
          <button v-for="item in filterLabels" :key="item.key" type="button" :class="['infra-chip', { active: filter === item.key }]" :aria-pressed="filter === item.key" @click="filter = item.key">
            {{ t(item.label) }} <small>{{ counts[item.key] }}</small>
          </button>
          <input v-model="containerQuery" class="infra-search" type="search" :placeholder="t('infra.containerQuery')" :aria-label="t('infra.filterContainers')" />
        </div>

        <div v-if="visibleContainers.length" class="infra-procs infra-containers">
          <table>
            <thead>
              <tr>
                <SortHeader label="Container" :active="containerSort.key === 'name'" :dir="containerSort.dir" @sort="sortContainers('name')" />
                <SortHeader :label="t('infra.state')" :active="containerSort.key === 'state'" :dir="containerSort.dir" @sort="sortContainers('state')" />
                <SortHeader label="CPU" :active="containerSort.key === 'cpu'" :dir="containerSort.dir" @sort="sortContainers('cpu')" />
                <SortHeader :label="t('infra.memory')" :active="containerSort.key === 'memory'" :dir="containerSort.dir" @sort="sortContainers('memory')" />
                <SortHeader :label="t('infra.statusAndPorts')" :active="containerSort.key === 'status'" :dir="containerSort.dir" @sort="sortContainers('status')" />
                <th />
              </tr>
            </thead>
            <tbody>
              <template v-for="container in visibleContainers" :key="container.id">
                <tr>
                  <td>
                    <div class="infra-name"><strong>{{ container.name }}</strong><small>{{ container.image }}</small></div>
                  </td>
                  <td><span class="infra-state-cell"><span :class="['infra-state', container.state]" aria-hidden="true" />{{ t(stateLabels[container.state]) }}</span></td>
                  <td class="infra-metric">{{ cpuLabel(container) }}</td>
                  <td class="infra-metric">{{ memoryLabel(container) }}</td>
                  <td class="infra-cmd" :title="container.status">{{ container.status }}<template v-if="container.ports.length"> · {{ container.ports.join(" · ") }}</template></td>
                  <td class="infra-proc-act">
                    <template v-if="pendingOf(container)">
                      <span class="infra-awaiting">{{ t("infra.waitsForYou") }}</span>
                      <button type="button" class="action-primary" @click="emit('confirm', pendingOf(container)!.id)">{{ t("common.approve") }}</button>
                      <button type="button" class="action-secondary" @click="emit('reject', pendingOf(container)!.id)">{{ t("common.reject") }}</button>
                    </template>
                    <template v-else-if="pendingRemoval(container)">
                      <span class="infra-awaiting">{{ t("infra.removalWaits") }}</span>
                      <button type="button" class="action-primary" @click="emit('review')">{{ t("agents.reviewAction") }}</button>
                      <button type="button" class="action-secondary" @click="emit('reject', pendingRemoval(container)!.id)">{{ t("common.reject") }}</button>
                    </template>
                    <template v-else>
                      <button v-if="container.state === 'running'" type="button" class="infra-act" @click="toggleContainerProcesses(container)">{{ openProcesses === container.id ? t("infra.hideProcesses") : t("infra.processes") }}</button>
                      <button v-for="action in actionsFor(container)" :key="action" type="button" class="infra-act" @click="ask(container, action)">{{ t(actionLabels[action]) }}</button>
                      <button v-if="container.controllable && container.state !== 'running'" type="button" class="infra-act infra-danger" @click="askRemove(container)">{{ t("common.delete") }}</button>
                      <span v-if="!container.controllable" class="infra-readonly">{{ t("infra.readOnly") }}</span>
                    </template>
                  </td>
                </tr>
                <tr v-if="openProcesses === container.id" class="infra-subrow">
                  <td colspan="6">
                    <p v-if="containerProcessesError" class="log-error">{{ containerProcessesError }}</p>
                    <p v-else-if="!containerProcesses.length" class="log-quiet">{{ t("infra.readingProcesses") }}</p>
                    <table v-else class="infra-subtable">
                      <thead><tr><th>PID</th><th>{{ t("infra.userColumn") }}</th><th>CPU</th><th>{{ t("infra.memColumn") }}</th><th>{{ t("infra.timeColumn") }}</th><th>{{ t("infra.commandColumn") }}</th></tr></thead>
                      <tbody><tr v-for="proc in containerProcesses" :key="proc.pid"><td>{{ proc.pid }}</td><td>{{ proc.user }}</td><td>{{ proc.cpuPercent }}%</td><td>{{ proc.memoryPercent }}%</td><td>{{ proc.elapsed }}</td><td class="infra-cmd" :title="proc.command">{{ proc.command }}</td></tr></tbody>
                    </table>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
        <p v-else class="log-quiet">{{ t("infra.noContainers") }}</p>
      </InfraPanel>
      </div>
    </div>

    <p v-if="casaosMissing" class="infra-hint">{{ t("infra.casaosMissing") }}</p>
  </div>
</template>

<style scoped>
.infra {
  display: grid;
  align-content: start;
  gap: 18px;
  min-height: 100%;
}

.infra-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  justify-content: space-between;
  gap: 14px 28px;
}

.infra-title p {
  margin: 8px 0 0;
  color: var(--text-faint);
  font-size: 14px;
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
  font-size: 14px;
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
  font-size: 14px;
  font-variant-numeric: tabular-nums;
}

.infra-grid {
  display: grid;
  grid-template-columns: minmax(300px, 380px) minmax(0, 1fr);
  gap: 40px 56px;
  align-items: start;
}

.infra-column {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 40px;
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
  font-size: 14px;
}

.infra-facts dt {
  color: var(--text-faint);
  font-size: 14px;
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
  flex-wrap: wrap;
  gap: 6px;
  margin-bottom: 10px;
}

.infra-chip {
  min-height: 40px;
  padding: 0 14px;
  border: 1px solid var(--hairline);
  border-radius: var(--r-xs);
  background: transparent;
  color: var(--text-dim);
  font-size: 14px;
  cursor: pointer;
  transition: border-color 0.12s var(--ease), color 0.12s var(--ease);
}

.infra-chip small {
  color: var(--text-faint);
  font-size: 14px;
}

.infra-chip:hover {
  color: var(--text);
}

.infra-chip.active,
.infra-chip.active small {
  border-color: var(--text);
  background: var(--text);
  color: var(--bg);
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
  background: var(--ok);
  box-shadow: none;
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
  font-size: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.infra-metric {
  color: var(--text-dim);
  font-size: 14px;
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
  min-height: 32px;
  padding: 0;
  color: var(--text);
  background: none;
  font-size: 14px;
  font-weight: 500;
  text-decoration: underline;
  text-decoration-color: var(--hairline-strong);
  text-underline-offset: 4px;
}

.infra-act:hover { text-decoration-color: currentColor; }

.infra-danger:hover { border-color: var(--danger); color: var(--danger); }

.infra-procs { overflow-x: auto; max-height: 340px; overflow-y: auto; }
.infra-containers { max-height: none; }
.infra-containers .infra-cmd { min-width: 130px; white-space: normal; }
.infra-name strong,
.infra-containers .infra-name small { white-space: normal; overflow-wrap: anywhere; }
.infra-containers .infra-name { min-width: 110px; }
.infra-containers td { vertical-align: middle; }
.infra-state-cell { display: inline-flex; align-items: center; gap: 8px; }
.infra-subrow > td { padding: 0 0 8px 16px; border-top: 0; }
.infra-subtable { width: 100%; }
.infra-procs thead th { position: sticky; top: 0; z-index: 1; background: var(--bg); }
.infra-procs table { width: 100%; border-collapse: collapse; font-size: 14px; font-variant-numeric: tabular-nums; }
.infra-procs th, .infra-procs td { padding: 7px 12px 7px 0; border-bottom: 1px solid var(--rule); text-align: left; white-space: nowrap; }
.infra-procs th { color: var(--text-faint); font-weight: 400; }
.infra-cmd { max-width: 210px; overflow: hidden; color: var(--text-dim); text-overflow: ellipsis; }
.infra-proc-act { text-align: right !important; }
.infra-proc-act > * + * { margin-left: 14px; }
.infra-search { flex: 0 1 260px; min-width: 0; margin-left: auto; }

.infra-awaiting,
.infra-readonly {
  color: var(--text-faint);
  font-size: 14px;
}

.infra-awaiting {
  color: var(--turn-text);
}

.infra-status {
  grid-area: status;
  overflow: hidden;
  color: var(--text-faint);
  font-size: 14px;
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
  font-size: 14px;
}

@media (max-width: 1180px) {
  .infra-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
