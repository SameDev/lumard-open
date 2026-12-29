import { t } from "../i18n/index.js";
import { reactive, ref } from "vue";
import type { Routine } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";
import { draft } from "../lib/draft.js";

export interface UseRoutinesDeps {
  newConversation: () => void;
}

export function useRoutines(deps: UseRoutinesDeps) {
  const routines = ref<Routine[]>([]);
  const routineForm = reactive({ name: "", prompt: "", dailyAt: "", eventTrigger: "" });

  async function loadRoutines() {
    try {
      routines.value = await request<Routine[]>("/v1/routines");
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("routines.loadFailed");
    }
  }

  async function saveRoutine() {
    if (!routineForm.name.trim() || !routineForm.prompt.trim()) return;
    try {
      const created = await request<Routine>("/v1/routines", {
        method: "POST",
        body: JSON.stringify({ name: routineForm.name, prompt: routineForm.prompt, ...(routineForm.dailyAt ? { dailyAt: routineForm.dailyAt } : {}), ...(routineForm.eventTrigger ? { eventTrigger: routineForm.eventTrigger } : {}) })
      });
      routines.value.unshift(created);
      routineForm.name = "";
      routineForm.prompt = "";
      routineForm.dailyAt = "";
      routineForm.eventTrigger = "";
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("routines.saveFailed"));
    }
  }

  async function toggleRoutineEnabled(routine: Routine) {
    try {
      const updated = await request<Routine>(`/v1/routines/${routine.id}`, { method: "PATCH", body: JSON.stringify({ enabled: !routine.enabled }) });
      const index = routines.value.findIndex((item) => item.id === routine.id);
      if (index !== -1) routines.value[index] = updated;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("routines.updateFailed"));
    }
  }

  async function setRoutineSchedule(routine: Routine, dailyAt: string) {
    try {
      const updated = await request<Routine>(`/v1/routines/${routine.id}`, { method: "PATCH", body: JSON.stringify({ dailyAt: dailyAt || null }) });
      const index = routines.value.findIndex((item) => item.id === routine.id);
      if (index !== -1) routines.value[index] = updated;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("routines.scheduleFailed"));
    }
  }

  async function setRoutineEventTrigger(routine: Routine, eventTrigger: string) {
    try {
      const updated = await request<Routine>(`/v1/routines/${routine.id}`, { method: "PATCH", body: JSON.stringify({ eventTrigger: eventTrigger || null }) });
      const index = routines.value.findIndex((item) => item.id === routine.id);
      if (index !== -1) routines.value[index] = updated;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("routines.triggerFailed"));
    }
  }

  function useRoutine(routine: Routine) {
    deps.newConversation();
    draft.value = routine.prompt;
    activity.value = [t("routines.prepared", { name: routine.name })];
  }

  async function deleteRoutine(routine: Routine) {
    if (!(await confirmDialog({ title: t("routines.deleteTitle"), message: t("routines.deleteMessage", { name: routine.name }), confirmLabel: t("common.erase"), danger: true }))) return;
    try {
      await request<void>(`/v1/routines/${routine.id}`, { method: "DELETE" });
      routines.value = routines.value.filter((item) => item.id !== routine.id);
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("routines.deleteFailed"));
    }
  }

  return { routines, routineForm, loadRoutines, saveRoutine, useRoutine, deleteRoutine, toggleRoutineEnabled, setRoutineSchedule, setRoutineEventTrigger };
}
