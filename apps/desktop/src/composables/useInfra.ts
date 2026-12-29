import { intlLocale, t, type MessageKey } from "../i18n/index.js";
import { computed, ref } from "vue";
import { containerProcessesResponseSchema, hostProcessesResponseSchema, infraSnapshotSchema, type ContainerProcess, type Confirmation, type HostProcess, type InfraContainer, type InfraContainerAction, type InfraSnapshot, type InfraSource } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { useCoreEvents } from "./useCoreEvents.js";

const refreshMs = 5_000;
const historySize = 60;

export interface InfraSample {
  at: number;
  cpu: number | null;
  rxRate: number | null;
  txRate: number | null;
}

const decimal = computed(() => new Intl.NumberFormat(intlLocale.value, { minimumFractionDigits: 1, maximumFractionDigits: 1 }));

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = -1;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${decimal.value.format(value)} ${units[unit]}`;
}

export function formatPercent(value: number): string {
  return `${decimal.value.format(value)}%`;
}

export function formatRate(bytesPerSecond: number | null): string {
  return bytesPerSecond === null ? "—" : `${formatBytes(bytesPerSecond)}/s`;
}

export function usagePercent(used: number | null, total: number | null): number | null {
  if (used === null || total === null || total <= 0) return null;
  return Math.min(100, Math.max(0, (used / total) * 100));
}

export function nextSample(previous: { at: number; rx: number | null; tx: number | null } | null, now: number, source: InfraSource): InfraSample {
  const host = source.host;
  const rx = host?.netRxBytes ?? null;
  const tx = host?.netTxBytes ?? null;
  const seconds = previous ? (now - previous.at) / 1000 : 0;
  const rate = (current: number | null, before: number | null) =>
    current === null || before === null || seconds <= 0 ? null : Math.max(0, (current - before) / seconds);
  return { at: now, cpu: host?.cpuPercent ?? null, rxRate: rate(rx, previous?.rx ?? null), txRate: rate(tx, previous?.tx ?? null) };
}

const actionKeys = { start: "wire.containerStart", stop: "wire.containerStop", restart: "wire.containerRestart" } as const satisfies Record<InfraContainerAction, MessageKey>;

export function actionDescription(action: InfraContainerAction, container: string, sourceLabel: string): string {
  return t(actionKeys[action], { name: container, source: sourceLabel });
}

export function actionsFor(container: InfraContainer): InfraContainerAction[] {
  if (!container.controllable) return [];
  if (container.state === "running" || container.state === "restarting") return ["restart", "stop"];
  if (container.state === "paused") return ["start", "stop"];
  return ["start"];
}

export function pendingFor(confirmations: Confirmation[], container: InfraContainer, sourceLabel: string): Confirmation | undefined {
  const descriptions = new Set((["start", "stop", "restart"] as const).map((action) => actionDescription(action, container.name, sourceLabel)));
  return confirmations.find((item) => item.toolName === "infra.container_action" && item.status === "pending" && descriptions.has(item.description));
}

export function removeDescription(container: string, sourceLabel: string): string {
  return t("wire.containerRemove", { name: container, source: sourceLabel });
}

export function killDescription(name: string, pid: number): string {
  return t("wire.processKill", { name, pid });
}

export function pendingRemoveFor(confirmations: Confirmation[], container: InfraContainer, sourceLabel: string): Confirmation | undefined {
  return confirmations.find((item) => item.toolName === "infra.container_remove" && item.status === "pending" && item.description === removeDescription(container.name, sourceLabel));
}

export function pendingKillFor(confirmations: Confirmation[], process: HostProcess): Confirmation | undefined {
  return confirmations.find((item) => item.toolName === "process.kill" && item.status === "pending" && item.description === killDescription(process.name, process.pid));
}

export function elapsedLabel(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}min`;
  if (seconds < 86_400) return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}min`;
  return `${Math.floor(seconds / 86_400)}d`;
}

export function useInfra(loadConfirmations: () => Promise<void>) {
  const snapshot = ref<InfraSnapshot | null>(null);
  const loading = ref(false);
  const error = ref("");
  const activeSourceId = ref("");
  const history = ref<Record<string, InfraSample[]>>({});
  const lastCounters = new Map<string, { at: number; rx: number | null; tx: number | null }>();
  let timer: number | undefined;
  let unsubscribe: (() => void) | undefined;

  const sources = computed(() => snapshot.value?.sources ?? []);
  const activeSource = computed(() => sources.value.find((source) => source.id === activeSourceId.value) ?? sources.value[0] ?? null);
  const activeHistory = computed(() => (activeSource.value ? history.value[activeSource.value.id] ?? [] : []));
  const casaosMissing = computed(() => snapshot.value !== null && !sources.value.some((source) => source.id === "casaos"));

  function record(source: InfraSource, now: number) {
    const sample = nextSample(lastCounters.get(source.id) ?? null, now, source);
    lastCounters.set(source.id, { at: now, rx: source.host?.netRxBytes ?? null, tx: source.host?.netTxBytes ?? null });
    history.value = { ...history.value, [source.id]: [...(history.value[source.id] ?? []), sample].slice(-historySize) };
  }

  async function load() {
    loading.value = true;
    try {
      const next = infraSnapshotSchema.parse(await request("/v1/infra"));
      const now = Date.now();
      next.sources.filter((source) => source.online).forEach((source) => record(source, now));
      snapshot.value = next;
      if (!next.sources.some((source) => source.id === activeSourceId.value)) activeSourceId.value = next.sources[0]?.id ?? "";
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("infra.loadFailed");
    } finally {
      loading.value = false;
    }
  }

  async function requestAction(source: InfraSource, container: InfraContainer, action: InfraContainerAction) {
    try {
      await request("/v1/tools/infra.container_action/request-confirmation", {
        method: "POST",
        body: JSON.stringify({
          description: actionDescription(action, container.name, source.label),
          input: { source: source.id, container: container.id, action }
        })
      });
      await loadConfirmations();
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("infra.requestFailed");
    }
  }

  async function requestRemove(source: InfraSource, container: InfraContainer) {
    try {
      await request("/v1/tools/infra.container_remove/request-confirmation", {
        method: "POST",
        body: JSON.stringify({ description: removeDescription(container.name, source.label), input: { source: source.id, container: container.id } })
      });
      await loadConfirmations();
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("infra.requestFailed");
    }
  }

  async function requestKill(process: HostProcess, signal: "term" | "kill" = "term") {
    try {
      await request("/v1/tools/process.kill/request-confirmation", {
        method: "POST",
        body: JSON.stringify({ description: killDescription(process.name, process.pid), input: { pid: process.pid, name: process.name, signal } })
      });
      await loadConfirmations();
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("infra.requestFailed");
    }
  }

  async function loadHostProcesses(sortBy: "cpu" | "memory", name: string): Promise<HostProcess[]> {
    const query = new URLSearchParams({ sortBy, ...(name.trim() ? { name: name.trim() } : {}) });
    return hostProcessesResponseSchema.parse(await request(`/v1/infra/processes?${query}`)).processes;
  }

  async function loadContainerProcesses(source: InfraSource, container: InfraContainer): Promise<ContainerProcess[]> {
    const query = new URLSearchParams({ source: source.id, container: container.id });
    return containerProcessesResponseSchema.parse(await request(`/v1/infra/container-processes?${query}`)).processes;
  }

  function start() {
    if (timer !== undefined) return;
    void load();
    timer = window.setInterval(() => { void load(); }, refreshMs);
    unsubscribe = useCoreEvents().on((event) => {
      if (event.type === "tool.completed" && ["infra.container_action", "infra.container_remove"].includes(String(event.payload.toolName ?? ""))) void load();
    });
  }

  function stop() {
    if (timer !== undefined) window.clearInterval(timer);
    timer = undefined;
    unsubscribe?.();
    unsubscribe = undefined;
  }

  return { snapshot, sources, activeSource, activeSourceId, activeHistory, casaosMissing, loading, error, load, requestAction, requestRemove, requestKill, loadHostProcesses, loadContainerProcesses, start, stop };
}
