<script setup lang="ts">
import { modelPurpose, modelSelectable } from "./lib/modelPurpose.js";
import { confirmDialog } from "./lib/confirm.js";
import EnaMask from "./components/voice/EnaMask.vue";
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import type { ActivityResponse, Confirmation, LlmProvider, Memory, Message, Project, Session, SettingsResponse, Task, UiPreferences } from "@lumard/contracts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition, PhysicalSize, primaryMonitor } from "@tauri-apps/api/window";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import ModelComparisons from "./components/ModelComparisons.vue";
import GeneratedMediaPanel from "./components/GeneratedMediaPanel.vue";
import ModelSelect from "./components/ModelSelect.vue";
import MarkdownContent from "./components/MarkdownContent.vue";
import QuestionDock from "./components/QuestionDock.vue";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import { coreUrl, token, errorMessage, request } from "./lib/api.js";
import { pageError } from "./lib/pageError.js";
import { activity } from "./lib/activity.js";
import { formatBytes, missionCode, stripMarkdownForSpeech } from "./lib/format.js";
import { draft } from "./lib/draft.js";
import { splitQuestions } from "./lib/questions.js";
import { useCapabilities } from "./composables/useCapabilities.js";
import { useRoutines } from "./composables/useRoutines.js";
import { useCoreEvents } from "./composables/useCoreEvents.js";
import { useEarState } from "./composables/useEarState.js";
import { clockLabel, useToday } from "./composables/useToday.js";
import { confirmationForMessage } from "./lib/confirmationStamp.js";
import { useConfirmations } from "./composables/useConfirmations.js";
import EnaCompanion from "./components/voice/EnaCompanion.vue";
import { useEna } from "./composables/useEna.js";
import { confirmationReactions, reactionForEvent } from "./lib/ena.js";
import type { ChatCubeMode } from "./lib/wire.js";
import AsciiSpinner from "./components/AsciiSpinner.vue";
import AgentHud from "./components/terminal/AgentHud.vue";
import { useTerminalHud } from "./composables/useTerminalHud.js";
import type { EnaMood, VoiceStageName } from "./lib/voiceStage.js";
import ConfirmationsModal from "./components/confirmations/ConfirmationsModal.vue";
import { useProjects } from "./composables/useProjects.js";
import WidgetDock from "./components/WidgetDock.vue";
import ConfigAlert from "./components/ConfigAlert.vue";
import MissionContextMenu from "./components/projects/MissionContextMenu.vue";
import MissionTree from "./components/projects/MissionTree.vue";
import ProjectFormModal from "./components/projects/ProjectFormModal.vue";
import { useTasks } from "./composables/useTasks.js";
import { useChatAttachments } from "./composables/useChatAttachments.js";
import { useSessions } from "./composables/useSessions.js";
import { useSettings, activityDate, formatCount, usagePercent, providerEnvironmentName } from "./composables/useSettings.js";
import CommandPalette from "./components/command-palette/CommandPalette.vue";
import { useMemories } from "./composables/useMemories.js";
import TodayPage from "./components/today/TodayPage.vue";
import { useRoutineAlerts } from "./composables/useRoutineAlerts.js";
import { useFocus } from "./composables/useFocus.js";

const LiveTerminal = defineAsyncComponent(() => import("./components/LiveTerminal.vue"));
const TerminalPanel = defineAsyncComponent(() => import("./components/TerminalPanel.vue"));
const CapabilitiesPanel = defineAsyncComponent(() => import("./components/capabilities/CapabilitiesPanel.vue"));
const RoutinesPage = defineAsyncComponent(() => import("./components/routines/RoutinesPage.vue"));
const InfraPage = defineAsyncComponent(() => import("./components/infra/InfraPage.vue"));
const IntegrationsPanel = defineAsyncComponent(() => import("./components/IntegrationsPanel.vue"));
const ProjectDetailPage = defineAsyncComponent(() => import("./components/projects/ProjectDetailPage.vue"));
const AgentsPage = defineAsyncComponent(() => import("./components/agents/AgentsPage.vue"));
const TasksPage = defineAsyncComponent(() => import("./components/tasks/TasksPage.vue"));
const MemoriesPanel = defineAsyncComponent(() => import("./components/memories/MemoriesPanel.vue"));
const WeeklyReviewPage = defineAsyncComponent(() => import("./components/review/WeeklyReviewPage.vue"));
const FocusPage = defineAsyncComponent(() => import("./components/focus/FocusPage.vue"));
const RoutineAlertsPanel = defineAsyncComponent(() => import("./components/focus/RoutineAlertsPanel.vue"));
const VoiceStage = defineAsyncComponent(() => import("./components/voice/VoiceStage.vue"));

/** `new URL(...).href` resolves at build time, no separate `?import` module fetch — a bare
 * `import x from "./x.svg"` triggers a WebKitGTK MIME-type bug in the Tauri dev webview
 * where the module request comes back as `image/svg+xml` instead of `text/javascript`,
 * crashing the whole module graph before Vue ever mounts. */
const lumardMark = new URL("./assets/lumard-mark.svg", import.meta.url).href;
type SpeechRecognitionConstructor = new () => SpeechRecognitionLike;
type SpeechRecognitionResultLike = ArrayLike<{ transcript: string }>;
interface SpeechRecognitionLike {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((event: { results: ArrayLike<SpeechRecognitionResultLike> }) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
}
const windowMode = new URLSearchParams(window.location.search).get("mode");
const nativeWindowLabel = ref("");
const isWidget = computed(() => windowMode === "widget" || nativeWindowLabel.value === "widget");
const isLauncher = computed(() => windowMode === "launcher" || nativeWindowLabel.value === "launcher");
const widgetOpening = ref(false);
const widgetExpandOrigin = ref<"left" | "right">("right");
const { capabilities, loadCapabilities } = useCapabilities();
const commandPaletteOpen = ref(false);
const commandQuery = ref("");
const commandPaletteRef = ref<InstanceType<typeof CommandPalette> | null>(null);
const selectedProviderId = ref("");
const selectedModel = ref("");
const activeNav = ref("Hoje");
type QuickCaptureKind = "task" | "note";
const quickCaptureKind = ref<QuickCaptureKind>("task");
const quickCaptureText = ref("");
const quickCaptureDetails = ref("");
const sidebarCollapsed = ref(false);
const moreNavOpen = ref(false);
const showActivity = ref(false);
const expandedImageUrl = ref<string | null>(null);
const settingsOpen = ref(false);
const settingsTab = ref("preferencias");
const {
  showPlusMenu,
  attachmentsInput,
  pendingAttachments,
  pendingImageAttachments,
  readingAttachments,
  onChatFilesSelected,
  captureChatScreenRegion,
  removeAttachment,
  handleChatPaste,
  handleChatDrop,
  removeChatImageAttachment,
  clearChatImageAttachments,
  buildMessageContent,
  toggleAttachmentMenu,
  skillsMenuOpen,
  skillQuery,
  skillOptions,
  pendingSkill,
  openSkillsMenu,
  onSkillQueryInput,
  chooseSkill,
  clearSkill
} = useChatAttachments();
const {
  session,
  sessions,
  selectingSessions,
  selectedSessionIds,
  projectSessions,
  selectedProjectId,
  messages,
  mode,
  streaming,
  thinking,
  activeAgent,
  thinkingLabel,
  sessionTerminals,
  dismissAgentTerminal,
  sessionFinishedAgents,
  dismissFinishedAgent,
  summarizeFinishedAgent,
  loadMessages,
  openSession,
  newConversation,
  send,
  cancel,
  changeProjectContext,
  loadGeneralSessions,
  toggleSessionSelection,
  toggleSessionChecked,
  toggleSelectAllSessions,
  deleteSession,
  deleteSelectedSessions,
  loadProjectSessions,
  refreshSessionLists
} = useSessions({
  selectedProviderId,
  selectedModel,
  showPlusMenu,
  pendingAttachments,
  pendingImageAttachments,
  buildMessageContent,
  clearChatImageAttachments,
  clearSkill,
  readingAttachments,
  isCoreReady: () => coreReady.value,
  isVoiceReplies: () => voiceReplies.value,
  isMainWindowFocused: () => mainWindowFocused.value,
  notify: (title, body) => notify(title, body),
  speakResponse,
  stopSpeaking,
  stopSpeechRecognition: () => speechRecognition?.stop(),
  setActiveNav: (nav) => { activeNav.value = nav; },
  projectName: (projectId) => projects.value.find((project) => project.id === projectId)?.name,
  activeProjectId: () => activeProjectId.value,
  beforeSend: () => {
    expandedImageUrl.value = null;
    awaitingOpenWhisprTranscript.value = false;
    if (openWhisprTranscriptTimeout !== undefined) window.clearTimeout(openWhisprTranscriptTimeout);
    if (openWhisprAutoSendTimeout !== undefined) window.clearTimeout(openWhisprAutoSendTimeout);
    openWhisprTranscriptTimeout = undefined;
    openWhisprAutoSendTimeout = undefined;
  }
});
watch(() => pendingImageAttachments.value.length, (count) => { if (!count) expandedImageUrl.value = null; });
const { memories, memoryForm, focusedMemoryId, editingMemoryId, editForm, loadMemories, saveMemory, deleteMemory, beginEdit, cancelEdit, updateMemory } = useMemories({ activeSessionId: () => session.value?.id });
const {
  internetSearchConfigured, envFileError, uiPreferences, llmProviders, voiceReplies, localControl, systemNotifications,
  ollamaPullName, ollamaPulls, ollamaDeleting, activityEntries, activityStats, selectedProvider, modelOptions,
  loadLlmProviders, saveLlmPreference, loadActivity, loadActivityStats, loadSettings, refreshConnections,
  pullOllamaModel, deleteOllamaModel, saveSettings, setDefaultMode, onDefaultModeChange,
  toggleVoiceReplies, toggleLocalControl, toggleSystemNotifications, notify
} = useSettings({
  mode,
  selectedProviderId,
  selectedModel,
  stopSpeaking,
  stopSpeechRecognition: () => speechRecognition?.stop()
});
const { routines, routineForm, loadRoutines, saveRoutine, useRoutine, deleteRoutine, toggleRoutineEnabled, setRoutineSchedule, setRoutineEventTrigger } = useRoutines({ newConversation });
const { confirmations, confirmationsOpen, pendingConfirmations, loadConfirmations, confirmPendingAction, rejectPendingAction } = useConfirmations({
  notify
});
const {
  projects,
  activeProjectId,
  projectFiles,
  projectResume,
  projectResumeLoading,
  showProjectForm,
  projectError,
  editingProjectId,
  projectFilesToUpload,
  projectForm,
  collapsedGroups,
  missionTree,
  groupPathOptions,
  toggleGroup,
  moveMission,
  renameProject,
  renameGroup,
  ungroupFolder,
  ungroupProject,
  activeProject,
  loadProjects,
  loadProjectFiles,
  loadProjectResume,
  selectProject,
  onProjectNameInput,
  onContextFilesInput,
  openNewProject,
  openEditProject,
  closeProjectForm,
  submitProjectForm,
  deleteProject,
  startProjectConversation
} = useProjects({ loadProjectSessions, refreshSessionLists, newConversation, setActiveNav: (nav) => { activeNav.value = nav; } });
const {
  tasks,
  taskForm,
  taskView,
  taskSprintFilter,
  taskBoardGroup,
  taskFilter,
  taskSearch,
  focusedTaskId,
  taskFilters,
  taskSearchTerm,
  taskSprint,
  visibleTasks,
  taskStats,
  taskBoardColumns,
  loadTasks,
  createTask,
  toggleTask,
  taskProjectName,
  taskPriorityLabel,
  deleteTask
} = useTasks({ projects });
const { alerts: routineAlerts, busy: routineAlertsBusy, loadAlerts: loadRoutineAlerts, createAlert: createRoutineAlert, updateAlert: updateRoutineAlert, skipToday: skipRoutineAlert, removeAlert: removeRoutineAlert } = useRoutineAlerts();
const { current: focusCurrent, nextStep: focusNextStep, history: focusHistory, preferences: focusPreferences, busy: focusBusy, loadFocus, startFocus, pauseFocus, resumeFocus, cancelFocus, finishFocus, savePreferences: saveFocusPreferences } = useFocus();
const activeProjectTasks = computed(() => !activeProjectId.value ? [] : tasks.value.filter((task) => task.projectId === activeProjectId.value).sort((left, right) => (right.priority === "high" ? 1 : 0) - (left.priority === "high" ? 1 : 0) || new Date(right.updatedAt).getTime() - new Date(left.updatedAt).getTime()));
const activeProjectHealth = computed(() => {
  const open = activeProjectTasks.value.filter((task) => task.status === "open");
  const high = open.filter((task) => task.priority === "high").length;
  const completed = activeProjectTasks.value.filter((task) => task.status === "completed").length;
  return { open, high, completed, total: activeProjectTasks.value.length, tone: high ? "attention" : open.length ? "active" : "quiet", label: high ? "Atenção necessária" : open.length ? "Em andamento" : "Sem pendências" };
});
const isListening = ref(false);
const speechStatus = ref("");
const openWhisprAvailable = ref(false);
const awaitingOpenWhisprTranscript = ref(false);
const mainWindowFocused = ref(true);
const activeTerminalId = ref("");
const piperSpeaking = ref(false);
const speakingMessageId = ref<string | null>(null);
const widgetChips = [
  { label: "Como está meu dia?", text: "Como está meu dia? Me dê o briefing." },
  { label: "O que está sujo?", text: "Quais repositórios dos meus projetos têm alterações não commitadas?" },
  { label: "Pendências", text: "O que está pendente para mim agora?" }
];
function sendQuick(text: string) {
  draft.value = text;
  void send();
}

const welcomeMessages = [
  { heading: "Olá. Bora fazer um negócio voar?", body: "Escolha uma conversa ou me conta o que vamos construir hoje." },
  { heading: "Bom te ver por aqui.", body: "O que você precisa resolver hoje?" },
  { heading: "E aí, o que a gente vai fazer acontecer?", body: "Estou pronto para continuar de onde paramos ou começar algo novo." },
  { heading: "Manda a próxima ideia.", body: "A gente organiza, decide e coloca para rodar juntos." }
] as const;
const welcomeMessage = ref(welcomeMessages[Math.floor(Math.random() * welcomeMessages.length)] ?? welcomeMessages[0]);
const welcomeSpeechStorageKey = "lumard:welcome-spoken:v1";
let speechRecognition: SpeechRecognitionLike | undefined;
let openWhisprDraftBefore = "";
let openWhisprTranscriptTimeout: number | undefined;
let openWhisprAutoSendTimeout: number | undefined;
let currentSpeechAudio: HTMLAudioElement | undefined;
const navItems: Array<{ key: string; icon: string; disabled?: boolean }> = [
  { key: "Hoje", icon: "fa-solid fa-sun" },
  { key: "Agentes", icon: "fa-solid fa-tower-broadcast" },
  { key: "Conversas", icon: "fa-solid fa-comments" },
  { key: "Tarefas", icon: "fa-solid fa-list-check" }
];
const secondaryNavItems: Array<{ key: string; icon: string }> = [
  { key: "Revisão", icon: "fa-solid fa-clipboard-check" },
  { key: "Foco", icon: "fa-solid fa-bullseye" },
  { key: "Rotinas", icon: "fa-solid fa-arrows-rotate" },
  { key: "Infra", icon: "fa-solid fa-server" },
  { key: "Terminal", icon: "fa-solid fa-terminal" }
];
const settingsTabs: Array<{ key: string; label: string; icon: string }> = [
  { key: "preferencias", label: "Preferências", icon: "fa-sliders" },
  { key: "memoria", label: "Memória", icon: "fa-brain" },
  { key: "auditoria", label: "Auditoria", icon: "fa-clipboard-list" },
  { key: "conexoes", label: "Conexões", icon: "fa-plug" },
  { key: "uso", label: "Uso", icon: "fa-gauge-high" },
  { key: "capacidades", label: "Capacidades", icon: "fa-wand-magic-sparkles" }
];
const { connect: connectEvents, disconnect: disconnectEvents, connected, on: onCoreEvent } = useCoreEvents();
const { summary: todaySummary, error: todayError, load: loadToday, media: todayMedia, rateAlert: rateTodayAlert, start: startToday, stop: stopToday } = useToday();

async function confirmFromToday(confirmation: Confirmation) {
  // A sensitive action needs its tool name typed — that friction lives in the modal.
  if (confirmation.risk === "dangerous") { confirmationsOpen.value = true; return; }
  await confirmPendingAction(confirmation.id);
  await loadToday();
}

async function cancelReminder(id: string) {
  try { await request(`/v1/reminders/${id}`, { method: "DELETE" }); }
  catch (error: unknown) { pageError.value = error instanceof Error ? error.message : "Não consegui cancelar o lembrete."; }
  await loadToday();
}

async function deleteTurn(id: string) {
  if (!(await confirmDialog({ title: "Excluir mensagem", message: "Excluir essa mensagem do histórico? Essa ação não pode ser desfeita.", confirmLabel: "Excluir", danger: true }))) return;
  try { await request(`/v1/messages/${id}`, { method: "DELETE" }); }
  catch (error: unknown) { pageError.value = error instanceof Error ? error.message : "Não consegui excluir a mensagem."; }
  await loadToday();
}

async function rateMessage(message: Message, verdict: "useful" | "incorrect") {
  try {
    await request(`/v1/messages/${encodeURIComponent(message.id)}/feedback`, { method: "PUT", body: JSON.stringify({ verdict }) });
    message.feedback = verdict;
    if (settingsTab.value === "auditoria") await loadActivityStats();
  } catch (error: unknown) {
    pageError.value = error instanceof Error ? error.message : "Não consegui avaliar a resposta.";
  }
}

async function rejectFromToday(id: string) {
  await rejectPendingAction(id);
  await loadToday();
}

const hudOpen = ref(false);
const { items: hudTerminals, dismiss: dismissHudTerminal } = useTerminalHud(() => localControl.value && !isLauncher.value);
const floatingHudTerminals = computed(() => {
  if (activeNav.value !== "Conversas") return hudTerminals.value;
  const inline = new Set(sessionTerminals.value.map((item) => item.id));
  return hudTerminals.value.filter((item) => !inline.has(item.id));
});
const { earState, followUp: earFollowUp, levels: earLevels, panel: earPanel, caption: earCaption, lastSeen: earLastSeen, clock: earClock, connect: connectEarState, disconnect: disconnectEarState } = useEarState();
const launcherExpanded = computed(() => Boolean(earCaption.value));
const launcherSize = computed(() => (launcherExpanded.value ? "wide" : "compact"));
watch(launcherSize, (size, previous) => {
  if (!isLauncher.value || size === previous) return;
  void invoke("set_launcher_size", { mode: size }).catch(() => undefined);
});
const earStateLabel = computed(() => earFollowUp.value && earState.value === "listening" ? "Pode continuar sem dizer Lumard" : ({ idle: "Diga “Lumard” para falar", listening: "Ouvindo…", thinking: "Pensando…", speaking: "Falando…", muted: "Microfone mudo" })[earState.value]);
let unlistenClose: (() => void) | undefined;
let unlistenWidgetFocus: (() => void) | undefined;
let unlistenMainFocus: (() => void) | undefined;
let unlistenOpenAgents: (() => void) | undefined;
let widgetOpeningTimer: number | undefined;
let coreRetryTimer: number | undefined;
let coreBootstrapRunning = false;
const coreReady = ref(false);
const retryingCore = ref(false);
let coreWasUnavailable = false;
let providerRefreshTimer: number | undefined;
let sectionRefreshTimer: number | undefined;
let welcomeSpeechTimer: number | undefined;
let welcomeSpeechStarted = false;
let launcherPointer: { x: number; y: number } | undefined;
let launcherDragged = false;
const generatingMedia = ref(false);
const chatCubeMode = computed<ChatCubeMode>(() => {
  if (streaming.value) return "streaming";
  if (thinking.value) return thinkingLabel.value === "Pensando…" ? "thinking" : "tool";
  return draft.value.trim() ? "typing" : "idle";
});
const chatEnaBase = computed<EnaMood>(() => {
  if (chatCubeMode.value === "streaming") return "responding";
  if (chatCubeMode.value === "thinking") return "thinking";
  if (chatCubeMode.value === "tool") return "working";
  if (chatCubeMode.value === "typing") return "curious";
  return voiceStage.value === "offline" ? "idle" : voiceStage.value;
});
const voiceOverlayOpen = computed(() => voiceReplies.value && !isWidget.value && !isLauncher.value);
const earOnline = computed(() => earLastSeen.value > 0 && earClock.value - earLastSeen.value < 45_000);
const voiceStage = computed<VoiceStageName>(() => {
  if (!earOnline.value) return "offline";
  if (earState.value === "muted") return "muted";
  if (piperSpeaking.value || earState.value === "speaking") return "speaking";
  if (earState.value === "thinking" || thinking.value) return "thinking";
  if (streaming.value) return "responding";
  return earState.value === "listening" ? "listening" : "idle";
});
const voiceStageLabel = computed(() => ({
  offline: "Ouvido offline",
  muted: "Microfone mudo",
  idle: "Diga “Lumard”",
  listening: "Ouvindo você…",
  thinking: "Pensando…",
  responding: "Respondendo…",
  speaking: "Falando…"
}[voiceStage.value]));
const voiceCaption = computed(() => streaming.value || earCaption.value);
const voiceStageHint = computed(() => {
  if (!earOnline.value) return "O lumard-ear não está respondendo · systemctl --user status lumard-ear";
  if (earState.value === "muted") return "Toque no microfone para voltar a ouvir";
  if (earFollowUp.value && earState.value === "listening") return "Pode continuar falando sem dizer Lumard";
  return "Toque no rosto para falar ou interromper · Esc para sair";
});
const voiceStageOpen = computed(() => hudOpen.value || voiceOverlayOpen.value);
function closeVoiceStage() {
  if (voiceOverlayOpen.value) toggleVoiceReplies();
  hudOpen.value = false;
}
const speechRecognitionAvailable = computed(() => {
  if (typeof window === "undefined") return false;
  const speechWindow = window as Window & { SpeechRecognition?: SpeechRecognitionConstructor; webkitSpeechRecognition?: SpeechRecognitionConstructor };
  return Boolean(speechWindow.SpeechRecognition ?? speechWindow.webkitSpeechRecognition);
});
const commandResults = computed(() => {
  const query = commandQuery.value.trim().toLowerCase();
  if (query.length < 2) return { sessions: [], projects: [], tasks: [], memories: [] };
  const match = (value: string) => value.toLowerCase().includes(query);
  return {
    sessions: sessions.value.filter((item) => match(item.title)).slice(0, 6),
    projects: projects.value.filter((item) => match(item.name)).slice(0, 6),
    tasks: tasks.value.filter((item) => match(item.title)).slice(0, 6),
    memories: memories.value.filter((item) => match(item.title) || match(item.content)).slice(0, 6)
  };
});
const commandResultsEmpty = computed(() => {
  const results = commandResults.value;
  return !results.sessions.length && !results.projects.length && !results.tasks.length && !results.memories.length;
});
const todayLabel = computed(() => new Intl.DateTimeFormat("pt-BR", { weekday: "long", day: "numeric", month: "long" }).format(new Date()));
const todayPriorityRank: Record<Task["priority"], number> = { high: 0, normal: 1, low: 2 };
function isSameLocalDay(value: string, reference = new Date()): boolean {
  const date = new Date(value);
  return date.getFullYear() === reference.getFullYear() && date.getMonth() === reference.getMonth() && date.getDate() === reference.getDate();
}
const todayOpenTasks = computed(() => tasks.value.filter((task) => task.status === "open").sort((left, right) => todayPriorityRank[left.priority] - todayPriorityRank[right.priority] || new Date(right.updatedAt).getTime() - new Date(left.updatedAt).getTime()).slice(0, 3));
const todayCompletedTasks = computed(() => tasks.value.filter((task) => task.status === "completed" && isSameLocalDay(task.updatedAt)).sort((left, right) => new Date(right.updatedAt).getTime() - new Date(left.updatedAt).getTime()).slice(0, 8));
const todayStats = computed(() => ({
  open: tasks.value.filter((task) => task.status === "open").length,
  high: tasks.value.filter((task) => task.status === "open" && task.priority === "high").length,
  completedToday: todayCompletedTasks.value.length,
  projects: new Set(tasks.value.filter((task) => task.status === "open" && task.projectId).map((task) => task.projectId)).size
}));
function currentWeekRange(reference = new Date()): { start: Date; end: Date } {
  const day = reference.getDay();
  const mondayOffset = day === 0 ? -6 : 1 - day;
  const start = new Date(reference);
  start.setDate(reference.getDate() + mondayOffset);
  start.setHours(0, 0, 0, 0);
  const end = new Date(start);
  end.setDate(start.getDate() + 6);
  end.setHours(23, 59, 59, 999);
  return { start, end };
}
function isInCurrentWeek(value: string): boolean {
  const date = new Date(value);
  const range = currentWeekRange();
  return date >= range.start && date <= range.end;
}
const reviewWeekLabel = computed(() => {
  const range = currentWeekRange();
  return `${new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "short" }).format(range.start).replace(".", "")} — ${new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "short" }).format(range.end).replace(".", "")}`;
});
const reviewCompletedTasks = computed(() => tasks.value.filter((task) => task.status === "completed" && isInCurrentWeek(task.updatedAt)).sort((left, right) => new Date(right.updatedAt).getTime() - new Date(left.updatedAt).getTime()).slice(0, 8));
const reviewAttentionTasks = computed(() => tasks.value.filter((task) => task.status === "open").sort((left, right) => todayPriorityRank[left.priority] - todayPriorityRank[right.priority] || new Date(left.updatedAt).getTime() - new Date(right.updatedAt).getTime()).slice(0, 8));
const reviewStats = computed(() => ({
  created: tasks.value.filter((task) => isInCurrentWeek(task.createdAt)).length,
  completed: tasks.value.filter((task) => task.status === "completed" && isInCurrentWeek(task.updatedAt)).length,
  open: tasks.value.filter((task) => task.status === "open").length,
  high: tasks.value.filter((task) => task.status === "open" && task.priority === "high").length,
  projects: new Set(tasks.value.filter((task) => isInCurrentWeek(task.updatedAt) && task.projectId).map((task) => task.projectId)).size
}));
const selectedModelOption = computed<string>({
  get: () => selectedProviderId.value && selectedModel.value ? `${selectedProviderId.value}:${selectedModel.value}` : "",
  set: (value) => {
    const option = modelOptions.value.find((item) => item.value === value);
    if (!option) return;
    selectedProviderId.value = option.providerId;
    selectedModel.value = option.model;
    void saveLlmPreference();
  }
});

watch(draft, (value) => {
  ena.touch();
  if (!awaitingOpenWhisprTranscript.value || value === openWhisprDraftBefore) return;
  if (openWhisprTranscriptTimeout !== undefined) window.clearTimeout(openWhisprTranscriptTimeout);
  if (openWhisprAutoSendTimeout !== undefined) window.clearTimeout(openWhisprAutoSendTimeout);
  speechStatus.value = voiceReplies.value ? "Transcrição recebida; enviando após a colagem…" : "Transcrição recebida do OpenWhispr.";
  openWhisprAutoSendTimeout = window.setTimeout(() => {
    awaitingOpenWhisprTranscript.value = false;
    openWhisprAutoSendTimeout = undefined;
    if (voiceReplies.value && draft.value.trim()) void send();
  }, 650);
});

async function openWidget() {
  try {
    await invoke("open_widget");
    return;
  } catch { /* browser preview or an older native build */ }
  try {
    const widget = await WebviewWindow.getByLabel("widget");
    if (widget) {
      await widget.show();
      await widget.setFocus();
      return;
    }
  } catch { /* browser preview or an older Tauri runtime */ }
  window.open(`${window.location.pathname}?mode=widget`, "lumard-widget", "popup,width=420,height=300");
}

async function openMainWindow() {
  try {
    await invoke("open_main");
    return;
  } catch { /* browser preview or an older native build */ }
  try {
    const main = await WebviewWindow.getByLabel("main");
    const launcher = await WebviewWindow.getByLabel("launcher");
    if (main) {
      await main.show();
      await main.setFocus();
    }
    await launcher?.hide();
    await getCurrentWindow().hide();
  } catch { window.close(); }
}

async function hideWidget() {
  try { await getCurrentWindow().hide(); }
  catch { window.close(); }
}

function launcherPointerDown(event: PointerEvent) {
  if (!isLauncher.value || event.button !== 0) return;
  launcherPointer = { x: event.clientX, y: event.clientY };
  launcherDragged = false;
}

async function launcherPointerMove(event: PointerEvent) {
  if (!isLauncher.value || !launcherPointer || event.buttons !== 1) return;
  const moved = Math.hypot(event.clientX - launcherPointer.x, event.clientY - launcherPointer.y);
  if (moved < 4 || launcherDragged) return;
  launcherDragged = true;
  try { await getCurrentWindow().startDragging(); }
  catch { /* browser preview */ }
}

function launcherPointerUp() {
  const wasDragging = launcherDragged;
  launcherPointer = undefined;
  if (wasDragging) window.setTimeout(() => { launcherDragged = false; }, 0);
}

async function playWidgetOpening() {
  try {
    const launcher = await WebviewWindow.getByLabel("launcher");
    if (launcher) {
      const [widgetPosition, launcherPosition] = await Promise.all([
        getCurrentWindow().outerPosition(),
        launcher.outerPosition()
      ]);
      widgetExpandOrigin.value = widgetPosition.x < launcherPosition.x ? "right" : "left";
    }
  } catch { /* browser preview */ }
  widgetOpening.value = false;
  window.requestAnimationFrame(() => { widgetOpening.value = true; });
  if (widgetOpeningTimer !== undefined) window.clearTimeout(widgetOpeningTimer);
  widgetOpeningTimer = window.setTimeout(() => { widgetOpening.value = false; }, 320);
}

async function startWidgetDrag(event: PointerEvent) {
  if (!isWidget.value || event.button !== 0) return;
  const target = event.target;
  if (target instanceof Element && target.closest("button, input, textarea, select, a")) return;
  try { await getCurrentWindow().startDragging(); }
  catch { /* browser preview */ }
}

async function launcherClick() {
  if (launcherDragged) {
    launcherDragged = false;
    return;
  }
  await openWidget();
}

async function sizeAndPositionLauncher() {
  if (!isLauncher.value) return;
  try {
    const current = getCurrentWindow();
    await current.setSize(new PhysicalSize(58, 58));
    const monitor = await primaryMonitor();
    if (!monitor) return;
    const area = monitor.workArea;
    const margin = 24;
    await current.setPosition(new PhysicalPosition(area.position.x + area.size.width - 58 - margin, area.position.y + area.size.height - 58 - margin));
  } catch { /* browser preview or compositor without positioning support */ }
}

async function loadLocalAuthToken() {
  if (token.value || !nativeWindowLabel.value) return;
  try {
    const localToken = await invoke<string>("read_local_auth_token");
    if (localToken.trim()) token.value = localToken.trim();
  } catch { /* no navegador, o token vem pela variável VITE_LUMARD_TOKEN */ }
}

function compactDate(value: string): string {
  return new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "2-digit" }).format(new Date(value));
}

function goStamp(message: Message): Confirmation | null {
  return confirmationForMessage(message.content, message.createdAt, confirmations.value);
}

function sessionDate(value: string): string {
  return new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "short" }).format(new Date(value));
}
async function sendEarCommand(command: "mute" | "unmute" | "listen") {
  try { await request("/v1/voice/command", { method: "POST", body: JSON.stringify({ command }) }); }
  catch (error: unknown) { speechStatus.value = error instanceof Error ? error.message : "Não consegui falar com o ouvido."; }
}

function toggleEarMute() {
  void sendEarCommand(earState.value === "muted" ? "unmute" : "mute");
}

async function toggleDictation() {
  if (voiceReplies.value) { speechStatus.value = "Desative o modo voz para usar o ditado."; return; }
  if (nativeWindowLabel.value && !isListening.value) {
    try {
      openWhisprAvailable.value = await invoke<boolean>("openwhispr_dictation_available");
    } catch { openWhisprAvailable.value = false; }
  }
  if (nativeWindowLabel.value && openWhisprAvailable.value) {
    const wasListening = isListening.value;
    try {
      document.querySelector<HTMLTextAreaElement>(".composer textarea, .widget-composer textarea")?.focus();
      await invoke("toggle_openwhispr_dictation");
      isListening.value = !isListening.value;
      if (isListening.value) {
        openWhisprDraftBefore = draft.value;
        awaitingOpenWhisprTranscript.value = false;
        speechStatus.value = "OpenWhispr ouvindo — clique novamente para encerrar.";
      } else {
        awaitingOpenWhisprTranscript.value = true;
        speechStatus.value = "OpenWhispr transcrevendo; o texto será inserido aqui.";
        openWhisprTranscriptTimeout = window.setTimeout(() => {
          awaitingOpenWhisprTranscript.value = false;
          openWhisprTranscriptTimeout = undefined;
          if (speechStatus.value.startsWith("OpenWhispr transcrevendo")) speechStatus.value = "A transcrição não chegou ao campo. Confira o auto-paste do OpenWhispr.";
        }, 45_000);
      }
    } catch (error: unknown) {
      if (!wasListening) isListening.value = false;
      speechStatus.value = error instanceof Error ? error.message : "Não consegui acionar o OpenWhispr.";
    }
    return;
  }
  if (isListening.value) { speechRecognition?.stop(); return; }
  const speechWindow = window as Window & { SpeechRecognition?: SpeechRecognitionConstructor; webkitSpeechRecognition?: SpeechRecognitionConstructor };
  const Recognition = speechWindow.SpeechRecognition ?? speechWindow.webkitSpeechRecognition;
  if (!Recognition) { speechStatus.value = nativeWindowLabel.value ? "OpenWhispr não foi detectado no KDE e esta webview não oferece ditado nativo." : "Ditado não é suportado neste navegador."; return; }
  try {
    const recognition = new Recognition();
    recognition.lang = "pt-BR";
    recognition.continuous = false;
    recognition.interimResults = false;
    recognition.onresult = (resultEvent) => {
      const transcript = resultEvent.results[resultEvent.results.length - 1]?.[0]?.transcript?.trim();
      if (transcript) {
        draft.value = `${draft.value.trim()}${draft.value.trim() ? " " : ""}${transcript}`;
        if (voiceReplies.value) { speechStatus.value = "Transcrição pronta; enviando."; window.setTimeout(() => { void send(); }, 0); }
        else speechStatus.value = "Transcrição inserida. Revise e envie quando quiser.";
      }
    };
    recognition.onerror = (errorEvent) => { speechStatus.value = errorEvent.error === "not-allowed" ? "Permissão de microfone negada." : `Ditado indisponível (${errorEvent.error}).`; };
    recognition.onend = () => { isListening.value = false; speechRecognition = undefined; };
    speechRecognition = recognition;
    speechStatus.value = "O ditado usa o serviço de fala do navegador/sistema.";
    isListening.value = true;
    recognition.start();
  } catch { speechStatus.value = "Não foi possível iniciar o microfone nesta janela."; isListening.value = false; }
}

function speakWithBrowserVoice(content: string, quiet = false) {
  if (!("speechSynthesis" in window) || typeof SpeechSynthesisUtterance === "undefined") { if (!quiet) speechStatus.value = "Voz de saída não está disponível nesta webview."; return; }
  window.speechSynthesis.cancel();
  const utterance = new SpeechSynthesisUtterance(content);
  utterance.lang = "pt-BR";
  const portugueseVoice = window.speechSynthesis.getVoices().find((voice) => voice.lang.toLowerCase().startsWith("pt"));
  if (portugueseVoice) utterance.voice = portugueseVoice;
  piperSpeaking.value = true;
  const finish = () => { piperSpeaking.value = false; };
  utterance.onerror = () => { if (!quiet) speechStatus.value = "A voz do sistema não conseguiu reproduzir a resposta."; finish(); };
  utterance.onend = finish;
  window.speechSynthesis.speak(utterance);
}

function stopSpeaking() {
  currentSpeechAudio?.pause();
  currentSpeechAudio = undefined;
  piperSpeaking.value = false;
  window.speechSynthesis?.cancel();
}

watch(piperSpeaking, (speaking) => { if (!speaking) speakingMessageId.value = null; });

function duckMusic(active: boolean) {
  void fetch(`${coreUrl}/v1/media/duck`, { method: "POST", headers: { "content-type": "application/json", ...(token.value ? { authorization: `Bearer ${token.value}` } : {}) }, body: JSON.stringify({ active }) }).catch(() => undefined);
}

watch(piperSpeaking, duckMusic);

function visibleText(message: Message): string {
  return message.role === "assistant" ? splitQuestions(message.content).text : message.content;
}

const dismissedQuestionsId = ref("");
const pendingQuestions = computed(() => {
  const last = messages.value.at(-1);
  if (!last || last.role !== "assistant" || thinking.value || streaming.value || dismissedQuestionsId.value === last.id) return null;
  const questions = splitQuestions(last.content).questions;
  return questions ? { id: last.id, questions } : null;
});

async function answerQuestions(text: string) {
  draft.value = text;
  await send();
}

function toggleSpeakMessage(message: Message) {
  if (speakingMessageId.value === message.id) { stopSpeaking(); return; }
  stopSpeaking();
  speakingMessageId.value = message.id;
  void speakResponse(message.content);
}

async function speakResponse(content: string, options: { quiet?: boolean } = {}) {
  const spoken = stripMarkdownForSpeech(splitQuestions(content).text);
  if (!spoken) return;
  const quiet = options.quiet ?? false;
  try {
    const response = await fetch(`${coreUrl}/v1/voice/speak`, { method: "POST", headers: { "content-type": "application/json", ...(token.value ? { authorization: `Bearer ${token.value}` } : {}) }, body: JSON.stringify({ text: spoken }) });
    if (!response.ok) throw new Error("VOICE_TTS_UNAVAILABLE");
    const blob = await response.blob();
    const url = URL.createObjectURL(blob);
    const audio = new Audio(url);
    currentSpeechAudio = audio;
    piperSpeaking.value = true;
    const finish = () => { if (currentSpeechAudio === audio) currentSpeechAudio = undefined; piperSpeaking.value = false; URL.revokeObjectURL(url); };
    audio.onended = finish;
    audio.onerror = () => { finish(); if (!quiet) speechStatus.value = "Voz local (Piper) indisponível; usando a voz do sistema."; speakWithBrowserVoice(spoken, quiet); };
    await audio.play();
  } catch {
    if (!quiet) speechStatus.value = "Voz local (Piper) indisponível; usando a voz do sistema.";
    speakWithBrowserVoice(spoken, quiet);
  }
}

function hasSpokenWelcome(): boolean {
  try { return window.localStorage.getItem(welcomeSpeechStorageKey) === "1"; }
  catch { return welcomeSpeechStarted; }
}

function markWelcomeAsSpoken() {
  try { window.localStorage.setItem(welcomeSpeechStorageKey, "1"); }
  catch { /* browser preview or storage blocked */ }
}

function speakWelcomeOnFirstOpen() {
  if (welcomeSpeechStarted || isWidget.value || isLauncher.value || messages.value.length || hasSpokenWelcome()) return;
  welcomeSpeechStarted = true;
  welcomeSpeechTimer = window.setTimeout(() => {
    welcomeSpeechTimer = undefined;
    markWelcomeAsSpoken();
    void speakResponse(welcomeMessage.value.heading, { quiet: true });
  }, 450);
}

function interruptVoice() {
  if (piperSpeaking.value) { stopSpeaking(); return; }
  if (thinking.value || streaming.value) { void cancel(); return; }
  void sendEarCommand("listen");
}


const ena = useEna();
watch(() => pendingConfirmations.value.length, (count, previous) => {
  if (count > previous) ena.react(confirmationReactions.pending(count));
  else if (count < previous) ena.react(confirmationReactions.resolved);
});

// Confirmations and Sessions subscribe to their own slice of this stream.
onCoreEvent((event) => {
  const reaction = reactionForEvent(event);
  if (reaction) ena.react(reaction);
  if (event.type === "project.changed" || (event.type === "tool.completed" && event.payload.tool === "project.update_path")) {
    void loadProjects();
    if (activeProjectId.value) void loadProjectResume(activeProjectId.value);
    return;
  }
  if ((event.type === "project.file_changed" || event.type === "project.commit_created") && event.payload.projectId === activeProjectId.value) void loadProjectResume(activeProjectId.value);
  if (event.type === "focus.updated" && activeProjectId.value) void loadProjectResume(activeProjectId.value);
  if (event.type === "terminal.opened") {
    activeTerminalId.value = String(event.payload.terminalId ?? "");
    activeNav.value = "Terminal";
    return;
  }
  if (event.type === "ollama.pull.progress") {
    const model = String(event.payload.model ?? "");
    if (!model) return;
    const total = Number(event.payload.total ?? 0);
    const completed = Number(event.payload.completed ?? 0);
    const percent = total > 0 ? Math.round((completed / total) * 100) : ollamaPulls.value[model]?.percent ?? 0;
    ollamaPulls.value = { ...ollamaPulls.value, [model]: { percent, status: String(event.payload.status ?? "") } };
    return;
  }
  if (event.type === "ollama.pull.completed") {
    const model = String(event.payload.model ?? "");
    const { [model]: _removed, ...rest } = ollamaPulls.value;
    ollamaPulls.value = rest;
    void refreshConnections();
    return;
  }
  if (event.type === "ollama.pull.failed") {
    const model = String(event.payload.model ?? "");
    pageError.value = String(event.payload.message ?? `Falha ao baixar ${model}.`);
    const { [model]: _removed, ...rest } = ollamaPulls.value;
    ollamaPulls.value = rest;
    return;
  }
  if (event.type === "ollama.model.deleted") {
    void refreshConnections();
    return;
  }
});

async function initializeCore() {
  if (isLauncher.value || coreReady.value || coreBootstrapRunning) return;
  coreBootstrapRunning = true;
  try {
    await loadLocalAuthToken();
    await loadSettings();
    await loadLlmProviders();
    await loadProjects();
    await loadGeneralSessions();
    await loadTasks();
    await loadMemories();
    await loadConfirmations();
    if (session.value?.id) {
      await loadMessages(session.value.id);
    } else {
      session.value = null;
      selectedProjectId.value = "";
      messages.value = [];
      streaming.value = "";
    }
    connectEvents();
    connectEarState();
    if (!isWidget.value) startToday();
    coreReady.value = true;
    speakWelcomeOnFirstOpen();
    if (coreWasUnavailable) activity.value.push("Core reconectado; conversa pronta.");
    coreWasUnavailable = false;
  } catch (error: unknown) {
    connected.value = false;
    disconnectEvents();
    if (!coreWasUnavailable) activity.value.push(error instanceof Error ? error.message : "Core indisponível");
    coreWasUnavailable = true;
  } finally {
    coreBootstrapRunning = false;
    if (coreRetryTimer !== undefined) window.clearTimeout(coreRetryTimer);
    coreRetryTimer = undefined;
    if (!coreReady.value) coreRetryTimer = window.setTimeout(() => { coreRetryTimer = undefined; void initializeCore(); }, 3000);
  }
}

async function retryCoreConnection() {
  if (retryingCore.value || isLauncher.value || coreBootstrapRunning) return;
  retryingCore.value = true;
  coreReady.value = false;
  connected.value = false;
  disconnectEvents();
  if (coreRetryTimer !== undefined) window.clearTimeout(coreRetryTimer);
  coreRetryTimer = undefined;
  activity.value.push("Tentando reconectar ao Core…");
  try { await initializeCore(); }
  finally { retryingCore.value = false; }
}

function selectNav(item: string) {
  activeNav.value = item;
  if (secondaryNavItems.some((entry) => entry.key === item)) moreNavOpen.value = true;
  pageError.value = "";
  if (item === "Hoje") { void loadTasks(); void loadMemories(); }
  if (item === "Conversas") void loadGeneralSessions();
  if (item === "Tarefas") void loadTasks();
  if (item === "Revisão") void loadTasks();
  if (item === "Foco") { void loadFocus(); void loadRoutineAlerts(); }
  if (item === "Rotinas") void loadRoutines();
}

function resumeProjectConversation() {
  const previous = projectSessions.value.find((item) => item.id === projectResume.value?.lastSession?.id);
  if (previous) void openSession(previous);
  else if (activeProjectId.value) newConversation(activeProjectId.value);
}

async function createQuickCapture() {
  const text = quickCaptureText.value.trim();
  if (!text) return;
  let saved = false;
  if (quickCaptureKind.value === "task") {
    taskForm.title = text;
    taskForm.details = quickCaptureDetails.value.trim();
    saved = await createTask();
  } else {
    memoryForm.category = "idea";
    memoryForm.title = text.slice(0, 120);
    memoryForm.content = quickCaptureDetails.value.trim() || text;
    saved = await saveMemory();
  }
  if (saved) {
    quickCaptureText.value = "";
    quickCaptureDetails.value = "";
  }
}

function formatResponseDuration(durationMs: number): string {
  if (durationMs < 1000) return `${Math.round(durationMs)} ms`;
  return `${(durationMs / 1000).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} s`;
}

function toggleSidebar() { sidebarCollapsed.value = !sidebarCollapsed.value; }

function openCommandPalette() {
  commandPaletteOpen.value = true;
  commandQuery.value = "";
  void nextTick(() => commandPaletteRef.value?.focus());
}
function closeCommandPalette() { commandPaletteOpen.value = false; }
function goToSessionResult(item: Session) { closeCommandPalette(); void openSession(item); }
function goToProjectResult(item: Project) { closeCommandPalette(); selectProject(item.id); }
function goToTaskResult(item: Task) {
  closeCommandPalette();
  taskFilter.value = "all";
  taskSearch.value = "";
  focusedTaskId.value = item.id;
  selectNav("Tarefas");
  void nextTick(() => document.querySelector<HTMLElement>(`[data-task-id="${item.id}"]`)?.scrollIntoView({ block: "center", behavior: "smooth" }));
  window.setTimeout(() => { if (focusedTaskId.value === item.id) focusedTaskId.value = null; }, 1800);
}
function goToMemoryResult(item: Memory) {
  closeCommandPalette();
  focusedMemoryId.value = item.id;
  openSettings("memoria");
  void nextTick(() => document.querySelector<HTMLElement>(`[data-memory-id="${item.id}"]`)?.scrollIntoView({ block: "center", behavior: "smooth" }));
  window.setTimeout(() => { if (focusedMemoryId.value === item.id) focusedMemoryId.value = null; }, 1800);
}
function onGlobalKeydown(event: KeyboardEvent) {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    if (commandPaletteOpen.value) closeCommandPalette(); else openCommandPalette();
    return;
  }
  if (event.key === "Escape" && commandPaletteOpen.value) closeCommandPalette();
}

function openSettings(tab: string) {
  settingsTab.value = tab;
  settingsOpen.value = true;
  pageError.value = "";
  if (tab === "preferencias") void loadSettings();
  if (tab === "memoria") void loadMemories();
  if (tab === "auditoria") { void loadActivity(); void loadActivityStats(); }
  if (tab === "conexoes" || tab === "uso") void refreshConnections();
  if (tab === "capacidades") void loadCapabilities();
}

function closeSettings() { settingsOpen.value = false; }

onMounted(async () => {
  window.addEventListener("keydown", onGlobalKeydown);
  try { nativeWindowLabel.value = getCurrentWindow().label; } catch { /* browser preview */ }
  if (isWidget.value || isLauncher.value) {
    document.body.style.minWidth = "0";
    document.body.style.overflow = "hidden";
  }
  if (isLauncher.value) {
    document.documentElement.style.backgroundColor = "transparent";
    document.body.style.backgroundColor = "transparent";
  }
  if (isLauncher.value) { await sizeAndPositionLauncher(); await loadLocalAuthToken(); connectEarState(); return; }
  if (isWidget.value) {
    playWidgetOpening();
    try {
      unlistenWidgetFocus = await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (focused) void playWidgetOpening();
        else {
          widgetOpening.value = false;
          if (widgetOpeningTimer !== undefined) window.clearTimeout(widgetOpeningTimer);
        }
      });
    } catch { /* browser preview */ }
  } else {
    try { unlistenOpenAgents = await listen("open-agents", () => { settingsOpen.value = false; selectNav("Agentes"); }); }
    catch { /* browser preview */ }
    try { unlistenMainFocus = await getCurrentWindow().onFocusChanged(({ payload: focused }) => { mainWindowFocused.value = focused; }); }
    catch { /* browser preview */ }
  }
  try {
    unlistenClose = await getCurrentWindow().onCloseRequested(async (event) => {
      event.preventDefault();
      await invoke("main_closed");
    });
  } catch { /* browser preview */ }
  if (nativeWindowLabel.value) {
    try { openWhisprAvailable.value = await invoke<boolean>("openwhispr_dictation_available"); } catch { openWhisprAvailable.value = false; }
  }
  await initializeCore();
  providerRefreshTimer = window.setInterval(() => { void loadLlmProviders().catch(() => { /* a próxima verificação tentará novamente */ }); }, 15000);
  sectionRefreshTimer = window.setInterval(() => { if (settingsOpen.value && settingsTab.value === "auditoria") { void loadActivity().catch(() => { /* atualiza na próxima rodada */ }); void loadActivityStats(); } }, 10000);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onGlobalKeydown);
  disconnectEvents();
  unlistenClose?.();
  unlistenWidgetFocus?.();
  unlistenMainFocus?.();
  unlistenOpenAgents?.();
  clearChatImageAttachments();
  if (widgetOpeningTimer !== undefined) window.clearTimeout(widgetOpeningTimer);
  if (coreRetryTimer !== undefined) window.clearTimeout(coreRetryTimer);
  if (providerRefreshTimer !== undefined) window.clearInterval(providerRefreshTimer);
  if (sectionRefreshTimer !== undefined) window.clearInterval(sectionRefreshTimer);
  if (openWhisprTranscriptTimeout !== undefined) window.clearTimeout(openWhisprTranscriptTimeout);
  if (openWhisprAutoSendTimeout !== undefined) window.clearTimeout(openWhisprAutoSendTimeout);
  if (welcomeSpeechTimer !== undefined) window.clearTimeout(welcomeSpeechTimer);
  speechRecognition?.stop();
  stopSpeaking();
  disconnectEarState();
  stopToday();
});
</script>

<template>
  <main v-if="isLauncher" class="launcher-shell" :class="{ 'launcher-captioned': launcherExpanded }">
    <p v-if="earCaption" class="launcher-caption" aria-live="polite">{{ earCaption }}</p>
    <button class="launcher-button" :class="`launcher-${earState}`" type="button" :aria-label="`Abrir mini chat do Lumard · ${earStateLabel}`" :title="`${earStateLabel} · clique para abrir · arraste para mover`" @pointerdown="launcherPointerDown" @pointermove="launcherPointerMove" @pointerup="launcherPointerUp" @pointercancel="launcherPointerUp" @click="launcherClick"><EnaCompanion :base="earState" :size="32" :reactive="false" /></button>
  </main>

  <main v-else-if="isWidget" class="widget-shell" :class="{ 'widget-opening': widgetOpening, 'widget-origin-left': widgetExpandOrigin === 'left', 'widget-origin-right': widgetExpandOrigin === 'right' }">
    <header class="widget-header" title="Arraste para mover" @pointerdown="startWidgetDrag">
      <div class="widget-brand"><img class="widget-mark" :src="lumardMark" alt="" /><div><strong>Lumard</strong><small class="widget-voice" :class="`voice-${voiceStage}`"><i class="widget-voice-dot" aria-hidden="true" />{{ connected ? voiceStageLabel : 'Conversa local' }}</small></div></div>
      <div class="widget-header-actions"><button type="button" @click="openMainWindow">Abrir Lumard</button><button class="icon-button" type="button" aria-label="Fechar mini chat" @click="hideWidget"><i class="fa-solid fa-xmark" /></button></div>
    </header>
    <WidgetDock :pending="pendingConfirmations" :agents="hudTerminals" @confirm="confirmPendingAction($event)" @reject="rejectPendingAction($event)" @open-app="openMainWindow" />
    <div class="widget-messages">
      <template v-if="!messages.length && !streaming">
        <p class="widget-empty">{{ welcomeMessage.heading }}</p>
        <div class="widget-chips">
          <button v-for="chip in widgetChips" :key="chip.label" type="button" :disabled="!coreReady" @click="sendQuick(chip.text)">{{ chip.label }}</button>
        </div>
      </template>
      <p v-if="earCaption" class="widget-caption" aria-live="polite">{{ earCaption }}</p>
      <article v-for="message in messages.slice(-5)" :key="message.id" class="widget-message"><span :class="['role', { 'role-prisma': message.agent === 'prisma' }]" :aria-label="message.agent === 'prisma' ? 'Prisma, tutora de matemática' : undefined"><svg v-if="message.agent === 'prisma'" class="prisma-glyph" viewBox="0 0 20 20" aria-hidden="true"><path d="M10 1 19 18H1L10 1Zm0 4.2L4.6 15h10.8L10 5.2Zm0 0V15" /></svg>{{ message.agent === 'prisma' ? 'Prisma' : (message.role === 'user' ? 'Você' : 'Lumard') }}</span><MarkdownContent :content="visibleText(message)" /></article>
      <article v-if="streaming" class="widget-message"><span class="role">Lumard</span><MarkdownContent :content="splitQuestions(streaming).text" streaming /></article>
      <article v-if="thinking" class="widget-message thinking-message"><span class="role">Lumard</span><p class="thinking-indicator"><AsciiSpinner />{{ thinkingLabel }}</p></article>
    </div>
    <form class="widget-composer" @submit.prevent="send"><textarea v-model="draft" placeholder="Fale com o Lumard…" @keydown.enter.exact.prevent="send" /><button type="submit" aria-label="Enviar mensagem" :disabled="!draft.trim() || !coreReady"><i class="fa-solid fa-arrow-up" /></button></form>
  </main>

  <main v-else class="app-shell">
    <aside class="sidebar" :class="{ collapsed: sidebarCollapsed }">
      <div class="sidebar-top">
        <div class="brand"><img class="brand-mark" :src="lumardMark" alt="" /><span v-if="!sidebarCollapsed" class="brand-name">Lumard</span></div>
        <button class="icon-button sidebar-collapse-toggle" type="button" :aria-label="sidebarCollapsed ? 'Expandir barra lateral' : 'Recolher barra lateral'" @click="toggleSidebar"><i class="fa-solid" :class="sidebarCollapsed ? 'fa-angles-right' : 'fa-angles-left'" /></button>
      </div>

      <div class="sidebar-scroll">
        <nav class="navigation sidebar-block" aria-label="Navegação principal">
          <button v-for="item in navItems" :key="item.key" type="button" :disabled="item.disabled" :class="['nav-item', { active: activeNav === item.key, disabled: item.disabled }]" :aria-current="activeNav === item.key ? 'page' : undefined" :title="item.disabled ? `${item.key} — em breve` : item.key" @click="selectNav(item.key)"><span class="nav-icon"><i :class="item.icon" /></span><span v-if="!sidebarCollapsed">{{ item.key }}<small v-if="item.disabled" class="soon-tag">em breve</small></span></button>
          <button type="button" class="nav-item nav-more" :aria-expanded="moreNavOpen" :title="moreNavOpen ? 'Ocultar outras áreas' : 'Mostrar outras áreas'" @click="moreNavOpen = !moreNavOpen"><span class="nav-icon"><i class="fa-solid fa-ellipsis" /></span><span v-if="!sidebarCollapsed">Mais áreas</span><i v-if="!sidebarCollapsed" class="fa-solid fa-chevron-down nav-more-chevron" :class="{ open: moreNavOpen }" /></button>
          <div v-if="moreNavOpen" class="navigation-secondary">
            <button v-for="item in secondaryNavItems" :key="item.key" type="button" :class="['nav-item', { active: activeNav === item.key }]" :aria-current="activeNav === item.key ? 'page' : undefined" :title="item.key" @click="selectNav(item.key)"><span class="nav-icon"><i :class="item.icon" /></span><span v-if="!sidebarCollapsed">{{ item.key }}</span></button>
          </div>
        </nav>

        <section class="sidebar-block missions" aria-label="Projetos">
          <div v-if="!sidebarCollapsed" class="history-heading"><h2><i class="fa-solid fa-folder h-icon" aria-hidden="true" />Projetos</h2><button class="icon-button" type="button" aria-label="Novo projeto" title="Novo projeto" @click="openNewProject()"><i class="fa-solid fa-plus" /></button></div>
          <div class="mission-list">
            <MissionTree v-if="!sidebarCollapsed" :groups="missionTree.groups" :projects="missionTree.projects" :active-project-id="activeNav === 'Projetos' ? activeProjectId : ''" :collapsed-paths="collapsedGroups" :depth="0" @select="selectProject" @toggle="toggleGroup" @move="moveMission" @rename-project="renameProject" @rename-group="renameGroup" />
            <MissionContextMenu :projects="projects" :collapsed-paths="collapsedGroups" @open="selectProject" @conversation="startProjectConversation" @edit="openEditProject" @delete="deleteProject" @ungroup-project="ungroupProject" @new-in-group="openNewProject" @toggle-group="toggleGroup" @ungroup-folder="ungroupFolder" />
            <button v-for="project in sidebarCollapsed ? projects : []" :key="project.id" type="button" :class="['mission-item', { active: activeNav === 'Projetos' && activeProjectId === project.id }]" :title="project.name" @click="selectProject(project.id)"><code>{{ missionCode(project.name) }}</code></button>
            <p v-if="!projects.length && !sidebarCollapsed" class="empty-hint">Nenhum projeto ainda.</p>
          </div>
        </section>

        <div class="sidebar-block">
          <div v-if="!sidebarCollapsed" class="history-heading"><div><h2><i class="fa-solid fa-comments h-icon" aria-hidden="true" />Conversas</h2></div><div class="history-heading-actions"><button class="icon-button" type="button" :class="{ active: selectingSessions }" :aria-pressed="selectingSessions" aria-label="Selecionar conversas" title="Selecionar conversas" @click="toggleSessionSelection"><i class="fa-solid fa-square-check" /></button></div></div>
          <button class="new-conversation btn btn-sm" type="button" @click="newConversation()"><span class="plus"><i class="fa-solid fa-plus" /></span><span v-if="!sidebarCollapsed">Nova conversa</span></button>
          <template v-if="!sidebarCollapsed">
            <div v-if="selectingSessions" class="history-selection-bar"><button type="button" class="history-select-all" @click="toggleSelectAllSessions">{{ selectedSessionIds.size === sessions.length && sessions.length ? 'Limpar seleção' : 'Selecionar tudo' }}</button><span>{{ selectedSessionIds.size }} selecionada{{ selectedSessionIds.size === 1 ? '' : 's' }}</span><button class="panel-action" type="button" :disabled="!selectedSessionIds.size" @click="deleteSelectedSessions"><i class="fa-solid fa-trash" /> Excluir</button></div>
            <div v-if="sessions.length" class="history-list">
              <div v-for="item in sessions" :key="item.id" :class="['history-row', { active: session?.id === item.id && activeNav === 'Conversas' && !selectingSessions, checked: selectedSessionIds.has(item.id) }]">
                <button type="button" class="history-item" @click="selectingSessions ? toggleSessionChecked(item.id) : openSession(item)"><span v-if="selectingSessions" :class="['history-checkbox', { checked: selectedSessionIds.has(item.id) }]"><i v-if="selectedSessionIds.has(item.id)" class="fa-solid fa-check" /></span><span v-else class="history-icon"><i class="fa-solid fa-message" /></span><span><strong>{{ item.title }}</strong><small v-if="item.summary && item.summary !== item.title">{{ item.summary }}</small></span><time>{{ compactDate(item.startedAt) }}</time></button>
                <button v-if="!selectingSessions" type="button" class="history-item-delete" :aria-label="`Excluir ${item.title}`" title="Excluir conversa" @click.stop="deleteSession(item)"><i class="fa-solid fa-trash" /></button>
              </div>
            </div>
            <div v-else class="empty-hint">Nenhuma conversa geral ainda.</div>
          </template>
        </div>
      </div>
    </aside>

    <section class="main-area">
      <ConfigAlert :message="envFileError" />
      <header class="topbar"><button class="command-search" type="button" @click="openCommandPalette"><span class="search-icon"><i class="fa-solid fa-magnifying-glass" /></span><span>Buscar em projetos, sessões e memória</span><kbd>⌘ K</kbd></button><div class="topbar-actions"><span class="status" :class="{ online: connected }"><i class="status-dot fa-solid fa-circle" />{{ connected ? 'conectado' : retryingCore ? 'reconectando…' : 'desconectado' }}</span><button v-if="!connected" class="connection-refresh" type="button" :disabled="retryingCore" :aria-label="retryingCore ? 'Reconectando ao Core' : 'Tentar reconectar ao Core'" :title="retryingCore ? 'Reconectando ao Core…' : 'Tentar reconectar ao Core'" @click="retryCoreConnection"><i class="fa-solid fa-rotate" :class="{ 'fa-spin': retryingCore }" /></button><button class="icon-button" type="button" aria-label="Confirmações pendentes" title="Confirmações pendentes" @click="confirmationsOpen = true"><i class="fa-solid fa-bell" /><span v-if="pendingConfirmations.length" class="badge-count">{{ pendingConfirmations.length }}</span></button><button class="icon-button" type="button" aria-label="Configurações" title="Configurações" @click="openSettings('preferencias')"><i class="fa-solid fa-gear" /></button><span class="avatar"><i class="fa-solid fa-user" aria-hidden="true" /></span></div></header>

      <div v-if="activeNav === 'Hoje'" class="section-view page-view today-view">
        <TodayPage
          :today-label="todayLabel"
          :today-stats="todayStats"
          :open-tasks="todayOpenTasks"
          :completed-today="todayCompletedTasks"
          :projects="projects"
          :task-form="taskForm"
          :task-project-name="taskProjectName"
          :task-priority-label="taskPriorityLabel"
          :session-date="sessionDate"
          :quick-capture-kind="quickCaptureKind"
          :quick-capture-text="quickCaptureText"
          :quick-capture-details="quickCaptureDetails"
          :day="todaySummary"
          :day-error="todayError"
          :pending-confirmations="pendingConfirmations"
          :ear-state="earState"
          :ear-online="earOnline"
          @talk="sendEarCommand('listen')"
          @toggle-mute="toggleEarMute"
          @media="todayMedia"
          @confirm="confirmFromToday"
          @reject="rejectFromToday"
          @cancel-reminder="cancelReminder"
          @rate-alert="rateTodayAlert"
 @delete-turn="deleteTurn"
          @update:quick-capture-kind="quickCaptureKind = $event"
          @update:quick-capture-text="quickCaptureText = $event"
          @update:quick-capture-details="quickCaptureDetails = $event"
          @create="createQuickCapture"
          @toggle="toggleTask"
          @open-tasks="selectNav('Tarefas')"
          @open-infra="selectNav('Infra')"
          @open-hud="hudOpen = true"
        />
      </div>

      <div v-else-if="activeNav === 'Revisão'" class="section-view page-view review-view">
        <WeeklyReviewPage
          :week-label="reviewWeekLabel"
          :review-stats="reviewStats"
          :completed-tasks="reviewCompletedTasks"
          :attention-tasks="reviewAttentionTasks"
          :task-project-name="taskProjectName"
          :session-date="sessionDate"
          @open-tasks="selectNav('Tarefas')"
        />
      </div>

      <div v-else-if="activeNav === 'Foco'" class="section-view page-view focus-view">
        <FocusPage
          :projects="projects"
          :current="focusCurrent"
          :next-step="focusNextStep"
          :history="focusHistory"
          :preferences="focusPreferences"
          :busy="focusBusy"
          @start="startFocus"
          @pause="pauseFocus"
          @resume="resumeFocus"
          @cancel="cancelFocus"
          @finish="finishFocus"
          @preferences="saveFocusPreferences"
        />
        <RoutineAlertsPanel
          :alerts="routineAlerts"
          :busy="routineAlertsBusy"
          @create="createRoutineAlert"
          @toggle="(alert) => updateRoutineAlert(alert.id, { title: alert.title, message: alert.message, timeOfDay: alert.timeOfDay, weekdays: alert.weekdays, enabled: !alert.enabled })"
          @skip="skipRoutineAlert"
          @remove="removeRoutineAlert"
        />
      </div>

      <div v-else-if="activeNav === 'Projetos'" class="section-view page-view projects-view">
        <ProjectDetailPage
                :active-project="activeProject"
                :project-files="projectFiles"
          :resume="projectResume"
          :resume-loading="projectResumeLoading"
                :project-sessions="projectSessions"
                :project-health="activeProjectHealth"
                :session-date="sessionDate"
                @delete-session="deleteSession"
                @start-conversation="startProjectConversation"
                @resume-conversation="resumeProjectConversation"
                @edit="openEditProject"
                @delete="deleteProject"
                @context-files-selected="onContextFilesInput"
                @open-session="openSession"
                @toggle-task="toggleTask"
              />
      </div>

      <div v-else-if="activeNav === 'Tarefas'" class="section-view page-view tasks-view">
        <TasksPage
          :projects="projects"
          :task-form="taskForm"
          :task-view="taskView"
          :task-sprint-filter="taskSprintFilter"
          :task-board-group="taskBoardGroup"
          :task-filter="taskFilter"
          :task-search="taskSearch"
          :focused-task-id="focusedTaskId"
          :task-filters="taskFilters"
          :task-sprint="taskSprint"
          :visible-tasks="visibleTasks"
          :task-stats="taskStats"
          :task-board-columns="taskBoardColumns"
          :task-search-term="taskSearchTerm"
          :task-project-name="taskProjectName"
          :task-priority-label="taskPriorityLabel"
          :session-date="sessionDate"
          @update:task-view="taskView = $event"
          @update:task-sprint-filter="taskSprintFilter = $event"
          @update:task-board-group="taskBoardGroup = $event"
          @update:task-filter="taskFilter = $event"
          @update:task-search="taskSearch = $event"
          @create="createTask"
          @toggle="toggleTask"
          @delete="deleteTask"
        />
      </div>

      <div v-else-if="activeNav === 'Rotinas'" class="section-view page-view">
        <RoutinesPage :routines="routines" :routine-form="routineForm" @save="saveRoutine" @use="useRoutine" @delete="deleteRoutine" @toggle-enabled="toggleRoutineEnabled" @set-schedule="setRoutineSchedule" @set-event-trigger="setRoutineEventTrigger" />
      </div>

      <div v-else-if="activeNav === 'Agentes'" class="section-view page-view agents-view">
        <AgentsPage :local-control="localControl" @open="activeTerminalId = $event; activeNav = 'Terminal'" />
      </div>

      <div v-else-if="activeNav === 'Infra'" class="section-view page-view infra-view">
        <InfraPage :pending-confirmations="pendingConfirmations" :load-confirmations="loadConfirmations" @confirm="confirmPendingAction($event)" @reject="rejectPendingAction" @review="confirmationsOpen = true" />
      </div>

      <div v-else-if="activeNav === 'Terminal'" class="section-view page-view terminal-page">
        <TerminalPanel :core-url="coreUrl" :token="token" :enabled="localControl" :projects="projects" :project-id="activeProjectId" :focus-terminal-id="activeTerminalId" />
      </div>

      <div v-else-if="activeNav === 'Conversas'" class="conversation-page" :class="{ 'with-activity': showActivity }">
        <div class="conversation conversation-panel" :class="{ busy: thinking || Boolean(streaming) }">
          <div class="conversation-header"><div><h1>{{ session?.title ?? 'Nova conversa' }}</h1><p v-if="session?.summary && session.summary !== session.title" class="conversation-summary">{{ session.summary }}</p></div><div class="conversation-header-actions"><button type="button" class="log-link" :aria-pressed="showActivity" @click="showActivity = !showActivity">{{ showActivity ? 'ocultar atividade' : 'ver atividade' }}</button><span class="header-ena-stage" :class="{ 'media-generating': generatingMedia }"><EnaCompanion class="header-ena" :base="generatingMedia ? 'working' : chatEnaBase" :size="52" cube side="left" /></span></div></div>
          <div class="messages">
            <div v-if="!messages.length && !streaming" class="welcome"><img class="welcome-mark" :src="lumardMark" alt="" /><h2>{{ welcomeMessage.heading }}</h2><p>{{ welcomeMessage.body }}</p></div>
            <article v-for="message in messages" :key="message.id" :class="['message', message.role]"><div class="message-head"><span :class="['role', { 'role-prisma': message.agent === 'prisma' }]" :aria-label="message.agent === 'prisma' ? 'Prisma, tutora de matemática' : undefined"><svg v-if="message.agent === 'prisma'" class="prisma-glyph" viewBox="0 0 20 20" aria-hidden="true"><path d="M10 1 19 18H1L10 1Zm0 4.2L4.6 15h10.8L10 5.2Zm0 0V15" /></svg>{{ message.agent === 'prisma' ? 'Prisma' : (message.role === 'user' ? 'Você' : 'Lumard') }}</span><time>{{ clockLabel(message.createdAt) }}</time><button type="button" :class="['message-speak', { speaking: speakingMessageId === message.id }]" :aria-label="speakingMessageId === message.id ? 'Parar leitura' : 'Ler em voz alta'" :title="speakingMessageId === message.id ? 'Parar leitura' : 'Ler em voz alta'" @click="toggleSpeakMessage(message)"><i class="fa-solid" :class="speakingMessageId === message.id ? 'fa-stop' : 'fa-volume-high'" /></button><div v-if="message.role === 'assistant'" class="message-feedback"><button type="button" :class="{ selected: message.feedback === 'useful' }" :aria-pressed="message.feedback === 'useful'" aria-label="Resposta útil" title="Resposta útil" @click="rateMessage(message, 'useful')"><i class="fa-regular fa-thumbs-up" /></button><button type="button" :class="{ selected: message.feedback === 'incorrect' }" :aria-pressed="message.feedback === 'incorrect'" aria-label="Resposta incorreta" title="Resposta incorreta" @click="rateMessage(message, 'incorrect')"><i class="fa-regular fa-thumbs-down" /></button></div></div><div v-if="message.attachments?.length" class="chat-image-attachments"><img v-for="attachment in message.attachments" :key="`${message.id}-${attachment.fileName}`" :src="attachment.data" :alt="attachment.fileName" loading="lazy" /></div><MarkdownContent :content="visibleText(message)" /><p v-if="message.role === 'assistant' && goStamp(message)" :class="['message-go', goStamp(message)?.status]"><template v-if="goStamp(message)?.status === 'pending'"><span>Aguardando confirmação</span><button type="button" class="log-go" @click="confirmFromToday(goStamp(message)!)">Confirmar</button><button type="button" class="log-nogo" @click="rejectFromToday(goStamp(message)!.id)">Cancelar</button></template><template v-else-if="goStamp(message)?.status === 'confirmed'">Confirmado {{ clockLabel(goStamp(message)?.confirmedAt) }}</template><template v-else-if="goStamp(message)?.status === 'rejected'">Cancelado {{ clockLabel(goStamp(message)?.rejectedAt) }}</template><template v-else>Confirmação expirada</template></p><div :id="`generated-media-slot-${message.id}`" class="generated-media-slot" /><small v-if="message.provider">{{ message.provider }} · {{ message.model }}<template v-if="message.modelDurationMs != null && message.turnDurationMs != null"> · Pensou {{ formatResponseDuration(message.modelDurationMs) }} · respondeu em {{ formatResponseDuration(message.turnDurationMs) }}</template><template v-else-if="message.turnDurationMs != null"> · respondeu em {{ formatResponseDuration(message.turnDurationMs) }}</template></small></article>
            <GeneratedMediaPanel v-if="session" :session-id="session.id" :messages="messages" @generating-change="generatingMedia = $event" />
            <article v-if="streaming" class="message assistant"><span :class="['role', { 'role-prisma': activeAgent === 'prisma' }]">{{ activeAgent === 'prisma' ? 'Prisma' : 'Lumard' }}</span><MarkdownContent :content="splitQuestions(streaming).text" streaming /></article>
            <article v-if="thinking" class="message assistant thinking-message"><span :class="['role', { 'role-prisma': activeAgent === 'prisma' }]">{{ activeAgent === 'prisma' ? 'Prisma' : 'Lumard' }}</span><p class="thinking-indicator"><AsciiSpinner />{{ thinkingLabel }}</p></article>
            <div v-for="item in sessionFinishedAgents" :key="`done-${item.terminalId}`" class="agent-finished"><span><i class="fa-solid fa-flag-checkered" /> {{ item.title }} {{ item.reason === 'exited' ? 'encerrou' : 'parou de produzir saída' }}. Quer que eu resuma?</span><button type="button" class="panel-action primary-action" @click="summarizeFinishedAgent(item)">Resumir</button><button type="button" class="panel-action" @click="dismissFinishedAgent(item.terminalId)">Dispensar</button></div>
            <LiveTerminal v-for="item in sessionTerminals" :key="item.id" :core-url="coreUrl" :token="token" :terminal-id="item.id" :title="item.title" @dismiss="dismissAgentTerminal(item.id)" @open-in-terminal="activeTerminalId = item.id; activeNav = 'Terminal'" />
          </div>
          <div class="chat-model-controls">
            <ModelSelect aria-label="Modelo" v-model="selectedModelOption" :options="modelOptions" :disabled="!modelOptions.length" placeholder="Nenhum modelo conectado" />
            <select class="select select-bordered select-sm" v-model="mode" aria-label="Modo do modelo"><option value="auto">Auto</option><option value="private">Privado</option><option value="fast">Rápido</option><option value="think">Pensar</option></select>
          </div>
          <div v-if="pendingImageAttachments.length" class="chat-image-preview-list"><div v-for="attachment in pendingImageAttachments" :key="attachment.id" class="chat-image-preview"><button type="button" class="chat-image-expand" :aria-label="`Ampliar ${attachment.name}`" @click="expandedImageUrl = attachment.previewUrl"><img :src="attachment.previewUrl" :alt="attachment.name" /></button><span><strong>{{ attachment.name }}</strong><small>{{ formatBytes(attachment.sizeBytes) }}</small></span><button type="button" :aria-label="`Remover ${attachment.name}`" title="Remover imagem" @click="removeChatImageAttachment(attachment.id); expandedImageUrl = null"><i class="fa-solid fa-xmark" /></button></div></div>
          <div v-if="expandedImageUrl" class="chat-capture-overlay" role="dialog" aria-modal="true" aria-label="Prévia da captura" @click.self="expandedImageUrl = null"><div class="chat-capture-dialog"><button type="button" aria-label="Fechar prévia" @click="expandedImageUrl = null"><i class="fa-solid fa-xmark" /></button><img :src="expandedImageUrl" alt="Prévia ampliada da captura antes do envio" /></div></div>
          <QuestionDock v-if="pendingQuestions" :key="pendingQuestions.id" :questions="pendingQuestions.questions" @submit="answerQuestions" @dismiss="dismissedQuestionsId = pendingQuestions.id" />
          <div v-if="pendingSkill" class="attachment-chips"><span><i class="fa-solid fa-wand-magic-sparkles" />{{ pendingSkill.name }}<button type="button" :aria-label="`Remover habilidade ${pendingSkill.name}`" @click="clearSkill"><i class="fa-solid fa-xmark" /></button></span></div>
          <div v-if="pendingAttachments.length" class="attachment-chips"><span v-for="attachment in pendingAttachments" :key="attachment.id"><i class="fa-solid fa-file-lines" />{{ attachment.name }}<small v-if="attachment.truncated">trecho</small><button type="button" :aria-label="`Remover ${attachment.name}`" @click="removeAttachment(attachment.id)"><i class="fa-solid fa-xmark" /></button></span></div>
          <form class="composer" :class="{ 'has-image-attachment': pendingImageAttachments.length, busy: thinking || Boolean(streaming) }" @submit.prevent="send" @dragover.prevent @drop.prevent="handleChatDrop"><div class="composer-row"><span class="composer-prefix"><i class="fa-solid fa-chevron-right" /></span><textarea v-model="draft" placeholder="Diga ao Lumard o que deve acontecer… (Ctrl+V para colar imagem)" @paste="handleChatPaste" @keydown.enter.exact.prevent="send" /></div><div class="composer-actions"><div class="composer-tools"><div class="attachment-menu-wrap"><button class="composer-tool-button" type="button" aria-label="Anexar arquivo ou habilidade" :aria-expanded="showPlusMenu" title="Anexos e habilidades" @click="toggleAttachmentMenu"><i class="fa-solid fa-plus" /></button><div v-if="showPlusMenu" class="attachment-menu"><button type="button" @click="attachmentsInput?.click(); showPlusMenu = false"><i class="fa-solid fa-paperclip" /> Anexar arquivo</button><button type="button" @click="captureChatScreenRegion"><i class="fa-solid fa-crop-simple" /> Capturar região da tela</button><button v-if="!skillsMenuOpen" type="button" @click="openSkillsMenu"><i class="fa-solid fa-wand-magic-sparkles" /> Habilidades <small><i class="fa-solid fa-chevron-right" /></small></button><template v-else><input v-model="skillQuery" class="skill-search" type="search" placeholder="Buscar habilidade…" aria-label="Buscar habilidade" @input="onSkillQueryInput"><div class="skill-list"><button v-for="skill in skillOptions" :key="skill.name" type="button" :title="skill.description" @click="chooseSkill(skill)"><span>{{ skill.name }}</span><small v-if="!skill.trusted">externa</small></button><p v-if="!skillOptions.length" class="skill-empty">Nenhuma habilidade encontrada.</p></div></template></div><input ref="attachmentsInput" class="visually-hidden" type="file" multiple accept="image/*,.txt,.md,.markdown,.json,.csv,.yaml,.yml,.toml,.xml,.html,.css,.js,.jsx,.ts,.tsx,.vue,.py,.rs,.go,.sql,.sh,.log,text/*" @change="onChatFilesSelected" /></div><button class="composer-tool-button" :class="{ listening: isListening }" type="button" :disabled="voiceReplies" :aria-label="isListening ? 'Parar ditado' : 'Ditado por voz'" :title="voiceReplies ? 'Desative o modo voz para usar o ditado' : (isListening ? 'Parar ditado' : 'Ditado por voz')" @click="toggleDictation"><i class="fa-solid" :class="isListening ? 'fa-stop' : 'fa-microphone'" /></button><button class="composer-tool-button live-voice-button" :class="{ active: voiceReplies }" type="button" :aria-pressed="voiceReplies" aria-label="Ativar ou desativar modo voz" :title="voiceReplies ? 'Modo voz ativado' : 'Modo voz: acompanhar o ouvido do Lumard'" @click="toggleVoiceReplies"><i class="fa-solid fa-headset" /></button></div><span v-if="speechStatus" class="speech-status" :title="speechStatus"><i class="fa-solid fa-circle-info" /> {{ speechStatus }}</span><span class="composer-hint">{{ readingAttachments ? 'Lendo anexos…' : pendingImageAttachments.length ? `${pendingImageAttachments.length} imagem(ns) pronta(s) · Enter para enviar` : 'Enter para enviar' }}</span><button v-if="streaming || thinking" type="button" class="secondary" @click="cancel">Interromper</button><button type="submit" :disabled="(!draft.trim() && !pendingAttachments.length && !pendingImageAttachments.length) || !coreReady || readingAttachments" aria-label="Enviar mensagem"><i class="fa-solid fa-arrow-up" /></button></div></form>
          <div class="project-context"><select class="select select-bordered select-sm" :value="session?.projectId ?? selectedProjectId" aria-label="Projeto da conversa" @change="selectedProjectId = ($event.target as HTMLSelectElement).value; void changeProjectContext()"><option value="">Conversa geral</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></div>
        </div>
        <aside v-if="showActivity" class="activity"><div class="aside-title"><span>Atividade</span><span class="live"><i /> AO VIVO</span></div><div class="activity-list"><p v-if="!activity.length" class="muted">As ações do núcleo aparecerão aqui.</p><p v-for="(item, index) in activity" :key="index" class="activity-item"><span class="activity-marker">{{ index === activity.length - 1 ? '●' : '·' }}</span><span class="activity-text">{{ item }}</span></p></div></aside>
      </div>
    </section>

    <ProjectFormModal
      :open="showProjectForm"
      :project-form="projectForm"
      :project-files-to-upload="projectFilesToUpload"
      :project-error="projectError"
      :editing="!!editingProjectId"
      :group-options="groupPathOptions"
      @close="closeProjectForm"
      @submit="submitProjectForm"
      @name-input="onProjectNameInput"
      @context-files-selected="onContextFilesInput"
    />

    <div v-if="settingsOpen" class="modal-backdrop" @click.self="closeSettings">
      <div class="settings-modal">
        <aside class="settings-sidebar">
          <div class="settings-sidebar-top"><button class="icon-button" type="button" aria-label="Fechar" @click="closeSettings"><i class="fa-solid fa-xmark" /></button><h2>Configurações</h2></div>
          <nav class="settings-nav">
            <button v-for="tab in settingsTabs" :key="tab.key" type="button" :class="['settings-nav-item', { active: settingsTab === tab.key }]" @click="openSettings(tab.key)"><i class="fa-solid" :class="tab.icon" />{{ tab.label }}</button>
          </nav>
        </aside>
        <div class="settings-modal-body">
          <p v-if="pageError" class="page-error">{{ pageError }}</p>

          <template v-if="settingsTab === 'preferencias'">
            <div class="section-heading"><h1><i class="fa-solid fa-sliders h-icon" aria-hidden="true" />Preferências</h1><p>Preferências locais da conversa e privacidade.</p></div>
            <section class="settings-section"><div><h2>Modo padrão</h2><p>O modo selecionado será usado em novas mensagens. Pode ser alterado no chat.</p></div><select class="select select-bordered" :value="uiPreferences.defaultMode" @change="onDefaultModeChange"><option value="auto">Auto</option><option value="private">Privado</option><option value="fast">Rápido</option><option value="think">Pensar</option></select></section>
            <section class="settings-section"><div><h2><i class="fa-solid fa-headset h-icon" aria-hidden="true" />Modo voz</h2><p>Mostra o ouvido do Lumard (lumard-ear) em tela cheia, com o que ele ouviu e respondeu, e fala as respostas do chat. A escuta em si é sempre do lumard-ear: diga “Lumard” ou use o atalho “Lumard: falar”.</p></div><button type="button" :class="['toggle-control', { on: voiceReplies }]" :aria-pressed="voiceReplies" @click="toggleVoiceReplies"><span /></button></section>
            <section class="settings-section"><div><h2>Ditado OpenWhispr</h2><p>O microfone aciona o atalho Dictation do OpenWhispr pelo KDE e mantém o campo de conversa pronto para receber o texto.</p></div><span class="provider-status" :class="{ configured: openWhisprAvailable }">{{ openWhisprAvailable ? 'Conectado' : nativeWindowLabel ? 'Não detectado' : 'Navegador' }}</span></section>
            <section class="settings-section"><div><h2>Controle local</h2><p>Permite abrir aplicativos, iniciar Claude Code/Codex/OpenCode em projetos cadastrados e usar shells interativos neste computador. Desativar encerra os terminais abertos.</p></div><button type="button" :class="['toggle-control', { on: localControl }]" :aria-pressed="localControl" @click="toggleLocalControl"><span /></button></section>
            <section class="settings-section"><div><h2>Notificações do sistema</h2><p>Avisa quando o Lumard responde com a janela fora de foco, ou quando uma ação fica aguardando confirmação.</p></div><button type="button" :class="['toggle-control', { on: systemNotifications }]" :aria-pressed="systemNotifications" @click="toggleSystemNotifications"><span /></button></section>
            <section class="settings-section"><div><h2>Pesquisa na internet</h2><p>{{ internetSearchConfigured ? 'O Lumard pesquisa usando um Chromium local. A pesquisa continua desligada no modo Privado.' : 'Instale o Chromium (ou defina CHROMIUM_PATH no .env) e reinicie o Core para habilitar.' }}</p></div><span class="provider-status" :class="{ configured: internetSearchConfigured }">{{ internetSearchConfigured ? 'Configurada' : 'Desligada' }}</span></section>
            <div class="note-panel"><i class="fa-solid fa-microphone" /><p>No KDE com OpenWhispr ativo, clique para começar e clique novamente para encerrar. Com o modo voz ligado, o texto ditado é enviado automaticamente e a resposta é falada.</p></div>
          </template>

          <template v-else-if="settingsTab === 'memoria'">
            <MemoriesPanel :memories="memories" :memory-form="memoryForm" :edit-form="editForm" :editing-memory-id="editingMemoryId" :focused-memory-id="focusedMemoryId" :session-date="sessionDate" @save="saveMemory" @edit="beginEdit" @cancel-edit="cancelEdit" @update="updateMemory" @delete="deleteMemory" />
          </template>

          <template v-else-if="settingsTab === 'auditoria'">
            <div class="section-heading page-heading"><div><h1><i class="fa-solid fa-clipboard-list h-icon" aria-hidden="true" />Auditoria</h1><p>Histórico recente de respostas e consultas do Core.</p></div><button class="panel-action" type="button" @click="loadActivity(); loadActivityStats()"><i class="fa-solid fa-rotate" /> Atualizar</button></div>
            <div v-if="activityStats" class="activity-stats-grid">
              <article class="activity-stat-tile"><span class="activity-stat-value">{{ formatCount(activityStats.totalCalls) }}</span><span class="activity-stat-label">chamadas em {{ activityStats.rangeDays }} dias</span></article>
              <article class="activity-stat-tile"><span class="activity-stat-value">{{ formatCount(activityStats.completed) }}</span><span class="activity-stat-label">concluídas</span></article>
              <article class="activity-stat-tile" :class="{ 'activity-stat-warning': activityStats.failed > 0 }"><span class="activity-stat-value">{{ formatCount(activityStats.failed) }}</span><span class="activity-stat-label">falharam</span></article>
              <article class="activity-stat-tile" :class="{ 'activity-stat-warning': activityStats.pendingConfirmations > 0 }"><span class="activity-stat-value">{{ formatCount(activityStats.pendingConfirmations) }}</span><span class="activity-stat-label">confirmações pendentes</span></article>
            </div>
            <div v-if="activityStats && activityStats.byTool.length" class="activity-breakdown"><h3>Ferramentas mais usadas (7 dias)</h3><ul><li v-for="tool in activityStats.byTool" :key="tool.toolName"><strong>{{ tool.toolName }}</strong><span>{{ tool.count }}{{ tool.failed ? ` · ${tool.failed} falha(s)` : '' }}</span></li></ul></div>
            <ModelComparisons v-if="activityStats" :rows="activityStats.byRequestType" />
            <div v-if="activityStats?.recentTraces.length" class="activity-breakdown activity-traces"><h3>Etapas recentes por turno</h3><article v-for="trace in activityStats.recentTraces" :key="trace.turnId"><div><strong>{{ trace.requestType ?? 'resposta' }} · {{ trace.channel ?? 'canal desconhecido' }}</strong><span>{{ trace.provider ?? 'provedor desconhecido' }} · {{ trace.model ?? 'modelo desconhecido' }} · {{ trace.turnDurationMs === null ? 'duração indisponível' : `${(trace.turnDurationMs / 1000).toFixed(1)} s` }}</span></div><small>{{ activityDate(trace.startedAt) }} · {{ trace.requestedMode ?? 'modo indisponível' }} → {{ trace.resolvedMode ?? 'modo indisponível' }}<template v-if="trace.feedback"> · voto: {{ trace.feedback }}</template></small><ul v-if="trace.tools.length"><li v-for="(tool, index) in trace.tools" :key="`${trace.turnId}:${index}`"><strong>{{ tool.name }}</strong><span>{{ tool.status }}<template v-if="tool.durationMs !== null"> · {{ tool.durationMs }} ms</template></span></li></ul><small v-else>Sem chamadas de ferramenta</small></article></div>
            <div v-if="activityStats && activityStats.byModel.length" class="activity-breakdown"><h3>Respostas por modelo (7 dias)</h3><ul><li v-for="model in activityStats.byModel" :key="`${model.provider}:${model.model}`"><strong>{{ model.provider }} · {{ model.model }}</strong><span>{{ model.replies }} respostas · {{ model.useful }} úteis · {{ model.incorrect }} incorretas · {{ Math.round(model.durationMs / Math.max(model.llmCalls, 1)) }} ms/chamada</span></li></ul></div>
            <div v-if="activityStats && activityStats.recentFailures.length" class="activity-breakdown"><h3>Falhas recentes</h3><ul><li v-for="failure in activityStats.recentFailures" :key="failure.id"><strong>{{ failure.toolName }}</strong><span>{{ failure.summary ?? 'sem detalhe' }}</span><small>{{ activityDate(failure.startedAt) }}</small></li></ul></div>
            <div v-if="activityEntries.length" class="activity-timeline"><article v-for="entry in activityEntries" :key="entry.id"><span class="activity-record-icon"><i :class="['fa-solid', entry.kind === 'tool' ? 'fa-wrench' : 'fa-bolt']" /></span><div class="activity-record-copy"><div><strong>{{ entry.title }}</strong><span class="activity-state" :class="entry.status">{{ entry.status }}</span></div><p v-if="entry.detail">{{ entry.detail }}</p><small>{{ activityDate(entry.createdAt) }}</small></div></article></div>
            <div v-else class="empty-panel page-empty"><EnaMask stage="curious" :size="56" /><strong>Sem atividade registrada</strong><span>As execuções e respostas aparecerão aqui.</span></div>
          </template>

          <template v-else-if="settingsTab === 'conexoes'">
            <div class="section-heading page-heading"><div><h1><i class="fa-solid fa-plug h-icon" aria-hidden="true" />Conexões</h1><p>Provedores e modelos disponíveis para o Lumard.</p></div><button class="panel-action" type="button" @click="refreshConnections"><i class="fa-solid fa-rotate" /> Descobrir modelos</button></div>
            <IntegrationsPanel />
            <div class="connection-selection"><label>Modelo ativo<ModelSelect v-model="selectedModelOption" :options="modelOptions" :disabled="!modelOptions.length" placeholder="Nenhum modelo disponível" /></label><span v-if="selectedProvider" class="connection-current"><i class="fa-solid fa-circle-check" /> {{ selectedProvider.label }} · {{ selectedModel }}</span></div>
            <div class="connection-list">
              <article v-for="provider in llmProviders" :key="provider.id" class="connection-card">
                <div class="connection-card-heading"><span class="connection-symbol"><i class="fa-solid" :class="provider.kind === 'ollama' ? 'fa-computer' : 'fa-cloud'" /></span><div><h2>{{ provider.label }}</h2><small>{{ provider.kind === 'ollama' ? 'Modelo local' : 'Provedor remoto' }}</small><small class="environment-name">{{ providerEnvironmentName(provider.id) }}</small></div><span class="provider-status" :class="{ configured: provider.configured }">{{ provider.configured ? 'Conectado' : 'Não configurado' }}</span></div>
                <div v-if="provider.models.length" class="model-list">
                  <span v-for="modelName in provider.models" :key="modelName" :class="['model-pill', { selected: selectedProviderId === provider.id && selectedModel === modelName }]">
                    <button type="button" class="model-pill-select" :disabled="!modelSelectable(modelName)" @click="selectedModelOption = `${provider.id}:${modelName}`"><i class="fa-solid fa-microchip" />{{ modelName }}<small class="model-purpose" :title="modelPurpose(modelName).detail">{{ modelPurpose(modelName).label }}</small></button>
                    <button v-if="provider.kind === 'ollama'" type="button" class="model-pill-remove" title="Excluir modelo" :disabled="ollamaDeleting[modelName]" @click.stop="deleteOllamaModel(modelName)"><i class="fa-solid" :class="ollamaDeleting[modelName] ? 'fa-spinner fa-spin' : 'fa-trash'" /></button>
                  </span>
                </div>
                <p v-else class="empty-hint">{{ provider.configured ? 'Nenhum modelo encontrado; atualize a lista.' : 'Configure as variáveis acima no .env local e reinicie o Core.' }}</p>
                <div v-if="provider.kind === 'ollama'" class="ollama-manage">
                  <div v-for="(pull, name) in ollamaPulls" :key="name" class="ollama-pull-progress"><span>Baixando {{ name }}… {{ pull.status }}</span><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: pull.percent + '%' }" /></div></div>
                  <form class="ollama-pull-form" @submit.prevent="pullOllamaModel"><input v-model="ollamaPullName" type="text" placeholder="ex: qwen2.5:7b" /><button type="submit" :disabled="!ollamaPullName.trim()"><i class="fa-solid fa-download" /> Baixar modelo</button></form>
                </div>
              </article>
            </div>
            <article class="connection-card search-connection"><div class="connection-card-heading"><span class="connection-symbol"><i class="fa-solid fa-magnifying-glass" /></span><div><h2>Busca na web (Chromium)</h2><small>Chromium headless local; somente a consulta é enviada ao DuckDuckGo.</small><small class="environment-name">CHROMIUM_PATH</small></div><span class="provider-status" :class="{ configured: internetSearchConfigured }">{{ internetSearchConfigured ? 'Conectado' : 'Não configurado' }}</span></div><p class="empty-hint">{{ internetSearchConfigured ? 'A ferramenta fica desligada no modo Privado.' : 'Instale o Chromium ou defina a variável no .env local e reinicie o Core.' }}</p></article>
            <div class="note-panel"><i class="fa-solid fa-lock" /><p>As credenciais são lidas do ambiente local e nunca exibidas nesta tela. Não cole chaves aqui nem em uma conversa.</p></div>
          </template>

          <template v-else-if="settingsTab === 'uso'">
            <div class="section-heading page-heading"><div><h1><i class="fa-solid fa-gauge-high h-icon" aria-hidden="true" />Uso</h1><p>Limite de requisições e tokens por provedor. OpenAI e Anthropic expõem isso nos cabeçalhos da própria resposta — atualiza a cada mensagem real, não é uma consulta ao vivo. Gemini e Ollama não expõem esse dado.</p></div><button class="panel-action" type="button" @click="refreshConnections"><i class="fa-solid fa-rotate" /> Atualizar</button></div>
            <div class="usage-list">
              <article v-for="provider in llmProviders" :key="provider.id" class="usage-card">
                <div class="usage-card-heading"><span class="connection-symbol"><i class="fa-solid" :class="provider.kind === 'ollama' ? 'fa-computer' : 'fa-cloud'" /></span><div><h2>{{ provider.label }}</h2><small v-if="provider.usage">Última consulta: {{ activityDate(provider.usage.capturedAt) }}</small></div></div>
                <p v-if="provider.kind === 'ollama'" class="empty-hint">Local, sem limite de uso.</p>
                <p v-else-if="!provider.configured" class="empty-hint">Não configurado.</p>
                <p v-else-if="!provider.usage" class="empty-hint">Ainda sem dados — envie uma mensagem por este provedor para capturar o limite.</p>
                <div v-else class="usage-bars">
                  <div v-if="provider.usage.requestsLimit !== undefined" class="usage-bar"><div class="usage-bar-label"><span>Requisições</span><span>{{ formatCount(provider.usage.requestsRemaining) }} / {{ formatCount(provider.usage.requestsLimit) }}</span></div><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: usagePercent(provider.usage.requestsRemaining, provider.usage.requestsLimit) + '%' }" /></div></div>
                  <div v-if="provider.usage.tokensLimit !== undefined" class="usage-bar"><div class="usage-bar-label"><span>Tokens</span><span>{{ formatCount(provider.usage.tokensRemaining) }} / {{ formatCount(provider.usage.tokensLimit) }}</span></div><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: usagePercent(provider.usage.tokensRemaining, provider.usage.tokensLimit) + '%' }" /></div></div>
                  <p v-if="provider.usage.requestsLimit === undefined && provider.usage.tokensLimit === undefined" class="empty-hint">A última resposta não trouxe cabeçalhos de limite.</p>
                </div>
              </article>
            </div>
          </template>

          <template v-else-if="settingsTab === 'capacidades'">
            <CapabilitiesPanel :capabilities="capabilities" @refresh="loadCapabilities" />
          </template>
        </div>
      </div>
    </div>

    <CommandPalette
      ref="commandPaletteRef"
      :open="commandPaletteOpen"
      :query="commandQuery"
      :results="commandResults"
      :results-empty="commandResultsEmpty"
      @update:query="commandQuery = $event"
      @close="closeCommandPalette"
      @select-session="goToSessionResult"
      @select-project="goToProjectResult"
      @select-task="goToTaskResult"
      @select-memory="goToMemoryResult"
    />

    <ConfirmationsModal :open="confirmationsOpen" :pending-confirmations="pendingConfirmations" @close="confirmationsOpen = false" @confirm="confirmPendingAction" @reject="rejectPendingAction" />

    <aside v-if="floatingHudTerminals.length && activeNav !== 'Terminal' && !isWidget && !isLauncher" class="agent-hud-stack" aria-label="Agentes em execução">
      <AgentHud v-for="item in floatingHudTerminals" :key="item.id" :core-url="coreUrl" :token="token" :item="item" @open="activeTerminalId = item.id; activeNav = 'Terminal'; closeVoiceStage()" @dismiss="dismissHudTerminal(item.id)" />
    </aside>
    <VoiceStage v-if="voiceStageOpen" :stage="voiceStage" :label="voiceStageLabel" :caption="voiceCaption" :hint="voiceStageHint" :levels="earLevels" :panel="earPanel" :ear-online="earOnline" :can-mute="voiceOverlayOpen" @close="closeVoiceStage" @mute="toggleEarMute" @interrupt="interruptVoice" />

    <ConfirmDialog />
  </main>
</template>
