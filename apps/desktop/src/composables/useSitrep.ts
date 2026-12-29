import { intlLocale, t } from "../i18n/index.js";
import { computed, ref } from "vue";
import { customProtocolRunSchema, protocolsResponseSchema, sitrepResponseSchema, voiceTurnResultSchema, type ProtocolsResponse, type SitrepResponse } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { useCoreEvents } from "./useCoreEvents.js";

const reloadDebounceMs = 3_000;
const cpuCores = navigator.hardwareConcurrency || 1;
const gbFormat = computed(() => new Intl.NumberFormat(intlLocale.value, { minimumFractionDigits: 1, maximumFractionDigits: 1 }));
const loadFormat = computed(() => new Intl.NumberFormat(intlLocale.value, { minimumFractionDigits: 2, maximumFractionDigits: 2 }));

export function formatBytesGb(bytes: number): string {
  if (bytes <= 0) return "0 GB";
  const gb = bytes / (1024 * 1024 * 1024);
  return `${gbFormat.value.format(gb)} GB`;
}

export function formatCpuLoad(load1m: number | undefined | null): string {
  if (load1m === undefined || load1m === null) return "—";
  return loadFormat.value.format(load1m);
}

function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

export function gitProjectsSummary(dirtyProjects: string[]): { clean: boolean; label: string } {
  if (!dirtyProjects.length) return { clean: true, label: t("sitrep.reposClean") };
  return { clean: false, label: t("sitrep.reposDirty", { projects: plural(dirtyProjects.length, t("tasks.projectOne"), t("tasks.projectMany")) }) };
}

export function dockerSummary(containers: string[]): { count: number; label: string } {
  if (!containers.length) return { count: 0, label: t("sitrep.noContainers") };
  return { count: containers.length, label: `${plural(containers.length, t("sitrep.containerOne"), t("sitrep.containerMany"))}` };
}

export function pendingSummary(tasks: number, reminders: number): string {
  if (!tasks && !reminders) return t("sitrep.nothingOpen");
  return [plural(tasks, t("sitrep.taskOne"), t("sitrep.taskMany")), plural(reminders, t("sitrep.reminderOne"), t("sitrep.reminderMany"))].join(" · ");
}

export function memoryUsedRatio(freeBytes: number, totalBytes: number): number {
  if (totalBytes <= 0) return 0;
  return Math.min(1, Math.max(0, 1 - freeBytes / totalBytes));
}

export function uptimeLabel(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h${String(minutes % 60).padStart(2, "0")}`;
  return `${Math.floor(hours / 24)}d ${hours % 24}h`;
}

export function namesSummary(names: string[], visible = 3): string {
  if (names.length <= visible) return names.join(", ");
  return `${names.slice(0, visible).join(", ")} +${names.length - visible}`;
}

export function useSitrep() {
  const sitrep = ref<SitrepResponse | null>(null);
  const loading = ref(false);
  const runningProtocol = ref(false);
  const briefing = ref(false);
  const error = ref("");
  let unsubscribe: (() => void) | undefined;
  let reloadTimer: number | undefined;

  const dirtyProjects = computed(() => sitrep.value?.dirtyProjects ?? []);
  const dockerContainers = computed(() => sitrep.value?.dockerContainers ?? []);
  const freeRamLabel = computed(() => formatBytesGb(sitrep.value?.system.memory.freeBytes ?? 0));
  const cpuLoadLabel = computed(() => formatCpuLoad(sitrep.value?.system.cpuLoad?.load1m));
  const memoryUsedPercent = computed(() =>
    Math.round(memoryUsedRatio(sitrep.value?.system.memory.freeBytes ?? 0, sitrep.value?.system.memory.totalBytes ?? 0) * 100)
  );
  const pendingGo = computed(() => sitrep.value?.pendingConfirmationsCount ?? 0);
  const protocolReply = ref("");
  const customProtocols = ref<ProtocolsResponse["custom"]>([]);
  const cpuHigh = computed(() => (sitrep.value?.system.cpuLoad?.load1m ?? 0) > cpuCores);
  const pendingLabel = computed(() => pendingSummary(sitrep.value?.openTasksCount ?? 0, sitrep.value?.remindersCount ?? 0));
  const uptime = computed(() => uptimeLabel(sitrep.value?.system.uptimeSeconds ?? 0));
  const updatedAt = ref<Date | null>(null);
  const spokenBriefing = computed(() => sitrep.value?.spoken ?? "");

  async function load() {
    loading.value = true;
    try {
      const data = await request("/v1/system/sitrep");
      sitrep.value = sitrepResponseSchema.parse(data);
      updatedAt.value = new Date();
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("sitrep.loadFailed");
    } finally {
      loading.value = false;
    }
  }

  function scheduleReload() {
    if (reloadTimer !== undefined) window.clearTimeout(reloadTimer);
    reloadTimer = window.setTimeout(() => {
      reloadTimer = undefined;
      void load();
    }, reloadDebounceMs);
  }

  async function speak(text: string) {
    const result = voiceTurnResultSchema.parse(
      await request("/v1/voice/turn", { method: "POST", body: JSON.stringify({ text }) })
    );
    return result.reply;
  }

  async function triggerVoiceBriefing() {
    briefing.value = true;
    try {
      await speak(t("wire.situation"));
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("sitrep.briefingFailed");
    } finally {
      briefing.value = false;
    }
  }

  async function runProtocol(kind: "focus" | "end_of_day") {
    runningProtocol.value = true;
    try {
      const text = kind === "focus" ? t("wire.focusProtocol") : t("wire.endDay");
      protocolReply.value = await speak(text);
      await load();
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("sitrep.protocolFailed");
    } finally {
      runningProtocol.value = false;
    }
  }

  async function loadProtocols() {
    try {
      customProtocols.value = protocolsResponseSchema.parse(await request("/v1/protocols")).custom;
    } catch {
      customProtocols.value = [];
    }
  }

  async function runCustomProtocol(id: string) {
    runningProtocol.value = true;
    try {
      const result = customProtocolRunSchema.parse(await request(`/v1/protocols/custom/${id}/run`, { method: "POST", body: "{}" }));
      protocolReply.value = result.message;
      await load();
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("sitrep.customProtocolFailed");
    } finally {
      runningProtocol.value = false;
    }
  }

  function start() {
    if (unsubscribe) return;
    void load();
    void loadProtocols();
    unsubscribe = useCoreEvents().on((event) => {
      if (event.type === "tool.completed" && /^protocol\.(save|delete)_custom$/.test(String(event.payload.toolName ?? ""))) {
        void loadProtocols();
      }
      if (
        event.type === "system.notification" ||
        event.type === "project.changed" ||
        event.type === "project.commit_created"
      ) {
        scheduleReload();
      }
    });
  }

  function stop() {
    if (reloadTimer !== undefined) window.clearTimeout(reloadTimer);
    reloadTimer = undefined;
    unsubscribe?.();
    unsubscribe = undefined;
  }

  return {
    sitrep,
    loading,
    runningProtocol,
    briefing,
    error,
    dirtyProjects,
    dockerContainers,
    freeRamLabel,
    cpuLoadLabel,
    memoryUsedPercent,
    pendingGo,
    protocolReply,
    customProtocols,
    runCustomProtocol,
    refresh: scheduleReload,
    cpuHigh,
    pendingLabel,
    uptime,
    updatedAt,
    spokenBriefing,
    load,
    triggerVoiceBriefing,
    runProtocol,
    start,
    stop
  };
}
