import { t } from "../i18n/index.js";
import { ref } from "vue";
import type { RoutineAlert, RoutineAlertInput } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";

export function useRoutineAlerts() {
  const alerts = ref<RoutineAlert[]>([]);
  const busy = ref(false);

  function fail(error: unknown, fallback: string) {
    pageError.value = error instanceof Error ? error.message : fallback;
  }

  async function loadAlerts() {
    try {
      alerts.value = await request<RoutineAlert[]>("/v1/routine-alerts");
    } catch (error) { fail(error, t("routineAlerts.loadFailed")); }
  }

  async function run(path: string, init: RequestInit): Promise<boolean> {
    busy.value = true;
    try {
      await request<unknown>(path, init);
      await loadAlerts();
      return true;
    } catch (error) { fail(error, t("routineAlerts.updateFailed")); return false; }
    finally { busy.value = false; }
  }

  const createAlert = (input: RoutineAlertInput) => run("/v1/routine-alerts", { method: "POST", body: JSON.stringify(input) });
  const updateAlert = (id: string, input: RoutineAlertInput) => run(`/v1/routine-alerts/${id}`, { method: "PATCH", body: JSON.stringify(input) });
  const skipToday = (id: string, skip: boolean) => run(`/v1/routine-alerts/${id}/skip`, { method: "POST", body: JSON.stringify({ skip }) });
  const removeAlert = (id: string) => run(`/v1/routine-alerts/${id}`, { method: "DELETE" });

  return { alerts, busy, loadAlerts, createAlert, updateAlert, skipToday, removeAlert };
}
