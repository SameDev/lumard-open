import { intlLocale, t } from "../i18n/index.js";
import { ref } from "vue";
import { todaySummarySchema, type MediaAction, type TodaySummary } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { useCoreEvents } from "./useCoreEvents.js";

const refreshMs = 60_000;

export function clockLabel(iso: string | null | undefined): string {
  if (!iso) return "—";
  return new Intl.DateTimeFormat(intlLocale.value, { hour: "2-digit", minute: "2-digit" }).format(new Date(iso));
}

export function useToday() {
  const summary = ref<TodaySummary | null>(null);
  const loading = ref(false);
  const error = ref("");
  let timer: number | undefined;
  let unsubscribe: (() => void) | undefined;
  let reloadTimer: number | undefined;

  async function load() {
    loading.value = true;
    try {
      summary.value = todaySummarySchema.parse(await request("/v1/today"));
      error.value = "";
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("today.loadFailed");
    } finally {
      loading.value = false;
    }
  }

  function scheduleReload() {
    if (reloadTimer !== undefined) window.clearTimeout(reloadTimer);
    reloadTimer = window.setTimeout(() => { reloadTimer = undefined; void load(); }, 800);
  }

  async function media(action: MediaAction) {
    try {
      await request(`/v1/media/${action}`, { method: "POST", body: "{}" });
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("today.spotifyFailed");
    }
    await load();
  }

  async function rateAlert(id: string, verdict: "useful" | "later" | "irrelevant") {
    try {
      await request(`/v1/notifications/${encodeURIComponent(id)}/feedback`, { method: "PUT", body: JSON.stringify({ verdict }) });
      await load();
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("today.rateFailed");
    }
  }

  function start() {
    if (timer !== undefined) return;
    void load();
    timer = window.setInterval(() => { void load(); }, refreshMs);
    unsubscribe = useCoreEvents().on((event) => {
      if (event.type === "system.notification" || event.type === "notification.feedback_recorded" || (event.type === "tool.completed" && /^media\./.test(String(event.payload.toolName ?? "")))) scheduleReload();
    });
  }

  function stop() {
    if (timer !== undefined) window.clearInterval(timer);
    if (reloadTimer !== undefined) window.clearTimeout(reloadTimer);
    timer = undefined;
    unsubscribe?.();
  }

  return { summary, loading, error, load, media, rateAlert, start, stop };
}
