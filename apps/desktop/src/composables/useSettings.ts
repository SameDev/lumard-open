import { intlLocale, t, useLanguage } from "../i18n/index.js";
import { modelSelectable, modelPurpose } from "../lib/modelPurpose.js";
import { computed, ref, type Ref } from "vue";
import { uiLanguageSchema, uiThemeSchema } from "@lumard/contracts";
import type { ActivityResponse, ActivityStats, LlmProvider, SettingsResponse, UiLanguage, UiPreferences, UiTheme } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";
import { useTheme } from "./useTheme.js";
import { getCurrentWindow } from "@tauri-apps/api/window";

type OllamaPullState = { percent: number; status: string; error?: string };

export function usagePercent(remaining: number | undefined, limit: number | undefined): number {
  if (remaining === undefined || limit === undefined || limit <= 0) return 0;
  return Math.max(0, Math.min(100, (remaining / limit) * 100));
}

export function activityDate(value: string): string {
  return new Intl.DateTimeFormat(intlLocale.value, { dateStyle: "medium", timeStyle: "short" }).format(new Date(value));
}

export function formatCount(value: number | undefined): string {
  return value === undefined ? "—" : value.toLocaleString(intlLocale.value);
}

export function providerEnvironmentName(providerId: string): string {
  if (providerId === "ollama") return "OLLAMA_BASE_URL · OLLAMA_MODEL";
  if (providerId === "openai") return "OPENAI_API_KEY · OPENAI_MODEL";
  if (providerId === "anthropic") return "ANTHROPIC_API_KEY · ANTHROPIC_MODEL";
  if (providerId === "gemini") return "GEMINI_API_KEY · GEMINI_MODEL";
  return t("settings.localEnvironment");
}

export interface UseSettingsDeps {
  mode: Ref<"auto" | "private" | "fast" | "think">;
  selectedProviderId: Ref<string>;
  selectedModel: Ref<string>;
  stopSpeaking: () => void;
  stopSpeechRecognition: () => void;
}

export function useSettings(deps: UseSettingsDeps) {
  const internetSearchConfigured = ref(false);
  const envFileError = ref<string | null>(null);
  const uiPreferences = ref<UiPreferences>({ defaultMode: "auto", voiceReplies: false, localControl: false, systemNotifications: false, theme: "system", language: useLanguage().language.value });
  const { theme, setTheme } = useTheme();
  const { language, setLanguage } = useLanguage();
  const llmProviders = ref<LlmProvider[]>([]);
  const voiceReplies = ref(false);
  const localControl = ref(false);
  const systemNotifications = ref(false);
  const ollamaPullName = ref("");
  const ollamaPulls = ref<Record<string, OllamaPullState>>({});
  const ollamaDeleting = ref<Record<string, boolean>>({});
  const activityEntries = ref<ActivityResponse["entries"]>([]);
  const activityStats = ref<ActivityStats | null>(null);

  const selectedProvider = computed(() => llmProviders.value.find((provider) => provider.id === deps.selectedProviderId.value));
  const modelOptions = computed(() => llmProviders.value.flatMap((provider) => provider.configured ? provider.models.map((model) => ({ value: `${provider.id}:${model}`, label: `${provider.label} · ${model}`, providerId: provider.id, model })) : []));

  async function loadLlmProviders() {
    const previousProviderId = deps.selectedProviderId.value;
    const previousModel = deps.selectedModel.value;
    const knownModels = new Set(modelOptions.value.map((option) => option.value));
    const data = await request<{ providers: LlmProvider[]; preference: { providerId: string | null; model: string | null } }>("/v1/llm/providers");
    data.providers = data.providers.map((provider) => ({ ...provider, models: provider.models.filter((model) => !["embeddings", "moderation", "transcription"].includes(modelPurpose(model).kind)) }));
    llmProviders.value = data.providers;
    const configured = data.providers.filter((provider) => provider.configured).map((provider) => ({ ...provider, models: provider.models.filter(modelSelectable) })).filter((provider) => provider.models.length);
    const current = configured.find((provider) => provider.id === previousProviderId && provider.models.includes(previousModel));
    const preferred = configured.find((provider) => provider.id === data.preference.providerId) ?? configured[0];
    const selected = current ?? preferred;
    deps.selectedProviderId.value = selected?.id ?? "";
    deps.selectedModel.value = current ? previousModel : selected?.models.includes(data.preference.model ?? "") ? data.preference.model ?? "" : selected?.models.find((model) => ["chat", "code", "reasoning"].includes(modelPurpose(model).kind)) ?? selected?.models[0] ?? "";
    const addedModels = modelOptions.value.filter((option) => !knownModels.has(option.value));
    if (knownModels.size && addedModels.length) activity.value.push(t("settings.newModels", { models: addedModels.map((option) => option.label).join(", ") }));
  }

  async function saveLlmPreference() {
    if (!deps.selectedProviderId.value || !deps.selectedModel.value) return;
    try {
      await request("/v1/llm/preferences", { method: "PATCH", body: JSON.stringify({ providerId: deps.selectedProviderId.value, model: deps.selectedModel.value }) });
      activity.value.push(t("settings.modelSelected", { provider: selectedProvider.value?.label ?? deps.selectedProviderId.value, model: deps.selectedModel.value }));
    } catch {
      activity.value.push(t("settings.modelSaveFailed"));
    }
  }

  async function loadActivity() {
    try {
      activityEntries.value = (await request<ActivityResponse>("/v1/activity")).entries;
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("settings.activityFailed");
    }
  }

  async function loadActivityStats() {
    try {
      activityStats.value = await request<ActivityStats>("/v1/activity/stats");
    } catch {
      // mantém o último resultado conhecido; a lista de atividade já mostra o erro
    }
  }

  async function loadSettings() {
    try {
      const result = await request<SettingsResponse>("/v1/settings");
      uiPreferences.value = result.preferences;
      setTheme(result.preferences.theme);
      setLanguage(result.preferences.language);
      deps.mode.value = result.preferences.defaultMode;
      voiceReplies.value = result.preferences.voiceReplies;
      localControl.value = result.preferences.localControl;
      systemNotifications.value = result.preferences.systemNotifications;
      internetSearchConfigured.value = result.internetSearchConfigured;
      envFileError.value = result.envFileError ?? null;
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("settings.loadFailed");
    }
  }

  async function refreshConnections() {
    try {
      await loadLlmProviders();
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("settings.providersFailed");
    }
  }

  async function pullOllamaModel() {
    const name = ollamaPullName.value.trim();
    if (!name || ollamaPulls.value[name]) return;
    ollamaPulls.value = { ...ollamaPulls.value, [name]: { percent: 0, status: t("settings.pullStarting") } };
    ollamaPullName.value = "";
    try {
      await request("/v1/llm/ollama/models", { method: "POST", body: JSON.stringify({ name }) });
    } catch (error: unknown) {
      const rest = { ...ollamaPulls.value };
      delete rest[name];
      ollamaPulls.value = rest;
      pageError.value = error instanceof Error ? error.message : t("settings.pullFailed");
    }
  }

  async function deleteOllamaModel(modelName: string) {
    if (!(await confirmDialog({ title: t("settings.deleteModelTitle"), message: t("settings.deleteModelMessage", { model: modelName }), confirmLabel: t("common.delete"), danger: true }))) return;
    ollamaDeleting.value = { ...ollamaDeleting.value, [modelName]: true };
    try {
      await request(`/v1/llm/ollama/models/${encodeURIComponent(modelName)}`, { method: "DELETE" });
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("settings.deleteModelFailed");
    } finally {
      const rest = { ...ollamaDeleting.value };
      delete rest[modelName];
      ollamaDeleting.value = rest;
    }
  }

  async function saveSettings() {
    const result = await request<SettingsResponse>("/v1/settings", { method: "PATCH", body: JSON.stringify(uiPreferences.value) });
    uiPreferences.value = result.preferences;
    deps.mode.value = result.preferences.defaultMode;
    voiceReplies.value = result.preferences.voiceReplies;
    localControl.value = result.preferences.localControl;
    systemNotifications.value = result.preferences.systemNotifications;
    internetSearchConfigured.value = result.internetSearchConfigured;
  }

  async function setDefaultMode(value: UiPreferences["defaultMode"]) {
    uiPreferences.value.defaultMode = value;
    deps.mode.value = value;
    try {
      await saveSettings();
      activity.value.push(t("settings.modeSaved", { mode: value }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("settings.saveFailed"));
    }
  }

  function onDefaultModeChange(event: Event) {
    void setDefaultMode((event.target as HTMLSelectElement).value as UiPreferences["defaultMode"]);
  }

  async function chooseTheme(next: UiTheme) {
    const previous = theme.value;
    setTheme(next);
    uiPreferences.value.theme = next;
    try {
      await saveSettings();
    } catch (error: unknown) {
      setTheme(previous);
      uiPreferences.value.theme = previous;
      activity.value.push(error instanceof Error ? error.message : t("settings.themeFailed"));
    }
  }

  function onThemeChange(event: Event) {
    const next = uiThemeSchema.safeParse((event.target as HTMLSelectElement).value);
    if (next.success) void chooseTheme(next.data);
  }

  async function chooseLanguage(next: UiLanguage) {
    const previous = language.value;
    setLanguage(next);
    uiPreferences.value.language = next;
    try {
      await saveSettings();
    } catch (error: unknown) {
      setLanguage(previous);
      uiPreferences.value.language = previous;
      activity.value.push(error instanceof Error ? error.message : t("settings.languageFailed"));
    }
  }

  function onLanguageChange(event: Event) {
    const next = uiLanguageSchema.safeParse((event.target as HTMLSelectElement).value);
    if (next.success) void chooseLanguage(next.data);
  }

  async function toggleVoiceReplies() {
    uiPreferences.value.voiceReplies = !uiPreferences.value.voiceReplies;
    if (!voiceReplies.value) {
      deps.stopSpeechRecognition();
      deps.stopSpeaking();
    }
    try {
      await saveSettings();
      activity.value.push(voiceReplies.value ? t("settings.voiceOn") : t("settings.voiceOff"));
    } catch (error: unknown) {
      uiPreferences.value.voiceReplies = !uiPreferences.value.voiceReplies;
      activity.value.push(error instanceof Error ? error.message : t("settings.saveFailed"));
    }
  }

  async function toggleLocalControl() {
    const previous = localControl.value;
    localControl.value = !previous;
    uiPreferences.value.localControl = localControl.value;
    try {
      await saveSettings();
      activity.value.push(localControl.value ? t("settings.localControlOn") : t("settings.localControlOff"));
    } catch (error: unknown) {
      localControl.value = previous;
      uiPreferences.value.localControl = previous;
      activity.value.push(error instanceof Error ? error.message : t("settings.saveFailed"));
    }
  }

  async function toggleSystemNotifications() {
    const previous = systemNotifications.value;
    const next = !previous;
    if (next && typeof Notification !== "undefined" && Notification.permission === "default") {
      try { await Notification.requestPermission(); } catch { /* browser preview or denied */ }
    }
    systemNotifications.value = next;
    uiPreferences.value.systemNotifications = next;
    try {
      await saveSettings();
      activity.value.push(next ? t("settings.notificationsOn") : t("settings.notificationsOff"));
    } catch (error: unknown) {
      systemNotifications.value = previous;
      uiPreferences.value.systemNotifications = previous;
      activity.value.push(error instanceof Error ? error.message : t("settings.saveFailed"));
    }
  }

  function notify(title: string, body: string) {
    if (!systemNotifications.value || typeof Notification === "undefined" || Notification.permission !== "granted") return;
    try {
      const notification = new Notification(title, { body });
      notification.onclick = () => { void getCurrentWindow().setFocus(); };
    } catch { /* WebView without notification support */ }
  }

  return {
    internetSearchConfigured, envFileError, uiPreferences, llmProviders, voiceReplies, localControl, systemNotifications,
    ollamaPullName, ollamaPulls, ollamaDeleting, activityEntries, activityStats, selectedProvider, modelOptions,
    loadLlmProviders, saveLlmPreference, loadActivity, loadActivityStats, loadSettings, refreshConnections,
    pullOllamaModel, deleteOllamaModel, saveSettings, setDefaultMode, onDefaultModeChange, chooseTheme, onThemeChange, onLanguageChange,
    toggleVoiceReplies, toggleLocalControl, toggleSystemNotifications, notify
  };
}
