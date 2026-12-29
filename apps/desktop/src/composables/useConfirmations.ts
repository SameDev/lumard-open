import { t } from "../i18n/index.js";
import { computed, ref } from "vue";
import type { Confirmation } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { useCoreEvents } from "./useCoreEvents.js";

export interface UseConfirmationsDeps {
  notify: (title: string, body: string) => void;
  /** Called after a confirmation resolves, so not-yet-extracted domains
   * can react to a specific toolName without this
   * composable knowing about them. */
  onResolved?: (toolName: string) => void;
}

export function useConfirmations(deps: UseConfirmationsDeps) {
  const confirmations = ref<Confirmation[]>([]);
  const confirmationsOpen = ref(false);

  const pendingConfirmations = computed(() => confirmations.value.filter((item) => item.status === "pending"));

  async function loadConfirmations() {
    try {
      confirmations.value = await request<Confirmation[]>("/v1/confirmations");
    } catch {
      // atualiza na próxima rodada
    }
  }

  async function confirmPendingAction(id: string, confirmText?: string) {
    const item = confirmations.value.find((confirmation) => confirmation.id === id);
    pageError.value = "";
    try {
      await request(`/v1/confirmations/${id}/confirm`, { method: "POST", ...(confirmText ? { body: JSON.stringify({ confirmText }) } : {}) });
      await loadConfirmations();
      if (item) deps.onResolved?.(item.toolName);
      confirmationsOpen.value = false;
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("confirmations.confirmFailed");
    }
  }

  async function rejectPendingAction(id: string) {
    pageError.value = "";
    try {
      await request(`/v1/confirmations/${id}/reject`, { method: "POST" });
      await loadConfirmations();
      confirmationsOpen.value = false;
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("confirmations.rejectFailed");
    }
  }

  useCoreEvents().on((event) => {
    if (event.type === "system.notification" && event.payload.confirmation === true) {
      void loadConfirmations();
      deps.notify("Lumard", String(event.payload.message ?? t("confirmations.waiting")));
    }
  });

  return { confirmations, confirmationsOpen, pendingConfirmations, loadConfirmations, confirmPendingAction, rejectPendingAction };
}
