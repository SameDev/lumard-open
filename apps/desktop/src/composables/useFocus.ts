import { onUnmounted, ref } from "vue";
import type { FinishFocusInput, FocusCurrent, FocusPreferences, FocusSession, StartFocusInput } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { useCoreEvents } from "./useCoreEvents.js";

interface FocusReply { session: FocusSession; changed?: boolean; previousNextStep?: string | null }

export function useFocus() {
  const current = ref<FocusSession | null>(null);
  const nextStep = ref<string | null>(null);
  const history = ref<FocusSession[]>([]);
  const preferences = ref<FocusPreferences>({ notifyStart: false, notifyBreaks: true });
  const busy = ref(false);

  function fail(error: unknown, fallback: string) {
    pageError.value = error instanceof Error ? error.message : fallback;
  }

  async function loadFocus() {
    try {
      const [now, sessions, prefs] = await Promise.all([
        request<FocusCurrent>("/v1/focus/current"),
        request<FocusSession[]>("/v1/focus"),
        request<FocusPreferences>("/v1/focus/preferences")
      ]);
      current.value = now.session;
      nextStep.value = now.nextStep;
      history.value = sessions;
      preferences.value = prefs;
      pageError.value = "";
    } catch (error) { fail(error, "Não foi possível carregar o foco."); }
  }

  async function act(path: string, init: RequestInit): Promise<boolean> {
    busy.value = true;
    try {
      const reply = await request<FocusReply>(path, init);
      current.value = reply.session;
      if (reply.previousNextStep !== undefined) nextStep.value = reply.previousNextStep;
      await loadFocus();
      return true;
    } catch (error) { fail(error, "Não foi possível atualizar o foco."); return false; }
    finally { busy.value = false; }
  }

  const post = (body?: unknown): RequestInit => ({ method: "POST", body: JSON.stringify(body ?? {}) });

  const startFocus = (input: StartFocusInput) => act("/v1/focus", post(input));
  const pauseFocus = (id: string) => act(`/v1/focus/${id}/pause`, post());
  const resumeFocus = (id: string) => act(`/v1/focus/${id}/resume`, post());
  const cancelFocus = (id: string) => act(`/v1/focus/${id}/cancel`, post());
  const finishFocus = (id: string, input: FinishFocusInput = {}) => act(`/v1/focus/${id}/finish`, post(input));

  async function savePreferences(next: FocusPreferences) {
    try {
      preferences.value = await request<FocusPreferences>("/v1/focus/preferences", { method: "PUT", body: JSON.stringify(next) });
    } catch (error) { fail(error, "Não foi possível salvar as preferências."); }
  }

  const unsubscribe = useCoreEvents().on((event) => {
    if (event.type === "focus.updated") void loadFocus();
  });
  onUnmounted(unsubscribe);

  return { current, nextStep, history, preferences, busy, loadFocus, startFocus, pauseFocus, resumeFocus, cancelFocus, finishFocus, savePreferences };
}
