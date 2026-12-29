import { t } from "../i18n/index.js";
import { onMounted, onUnmounted, ref } from "vue";
import { pullStatusSchema, type PullStatus } from "@lumard/contracts";
import { request } from "../lib/api.js";

const pollMs = 10_000;
const firstReadMs = 1_500;

export function usePullRequests() {
  const status = ref<PullStatus | null>(null);
  const error = ref("");
  let timer: number | undefined;
  let stopped = false;

  function schedule() {
    window.clearTimeout(timer);
    if (stopped) return;
    const reading = status.value?.enabled && !status.value.checkedAt;
    timer = window.setTimeout(() => void refresh(), reading ? firstReadMs : pollMs);
  }

  async function refresh() {
    if (!document.hidden) {
      try { status.value = pullStatusSchema.parse(await request<unknown>("/v1/pull-requests")); }
      catch { status.value = null; }
    }
    schedule();
  }

  async function setEnabled(enabled: boolean) {
    error.value = "";
    try { status.value = pullStatusSchema.parse(await request<unknown>("/v1/pull-requests", { method: "PUT", body: JSON.stringify({ enabled }) })); }
    catch (cause) { error.value = cause instanceof Error ? cause.message : t("common.optionFailed"); }
    schedule();
  }

  onMounted(refresh);
  onUnmounted(() => { stopped = true; window.clearTimeout(timer); });

  return { status, error, setEnabled };
}
