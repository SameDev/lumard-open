<script setup lang="ts">
import { intlLocale, speechLocale, t, useLanguage, type MessageKey } from "./i18n/index.js";
import { modelPurpose, modelSelectable } from "./lib/modelPurpose.js";
import { confirmDialog } from "./lib/confirm.js";
import Ele from "./components/mascot/Ele.vue";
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
import EleCompanion from "./components/mascot/EleCompanion.vue";
import { useTheme } from "./composables/useTheme.js";
import AppSidebar, { type NavItem } from "./components/shell/AppSidebar.vue";
import DecisionBand from "./components/shell/DecisionBand.vue";
import ConversationHistory from "./components/chat/ConversationHistory.vue";
import BrandMark from "./components/BrandMark.vue";
import { useEle } from "./composables/useEle.js";
import { chatTitle, untitledChat } from "./lib/chatTitle.js";
import type { NavKey } from "./lib/nav.js";
import { confirmationReactions, reactionForEvent } from "./lib/ele.js";
import type { ChatCubeMode } from "./lib/wire.js";
import AsciiSpinner from "./components/AsciiSpinner.vue";
import AgentHud from "./components/terminal/AgentHud.vue";
import { useTerminalHud } from "./composables/useTerminalHud.js";
import type { EleMood, VoiceStageName } from "./lib/voiceStage.js";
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
const activeNav = ref<NavKey>("today");
type QuickCaptureKind = "task" | "note";
const quickCaptureKind = ref<QuickCaptureKind>("task");
const quickCaptureText = ref("");
const quickCaptureDetails = ref("");
const sidebarCollapsed = ref(false);
const decisionsRead = ref(false);
const historyOpen = ref(false);
const showActivity = ref(false);
const { resolvedTheme } = useTheme();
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
  thinkingStep,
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
  pullOllamaModel, deleteOllamaModel, saveSettings, onDefaultModeChange, chooseTheme, onLanguageChange, onThemeChange,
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
  return { open, high, completed, total: activeProjectTasks.value.length, tone: high ? "attention" : open.length ? "active" : "quiet", label: high ? t("projects.toneAttention") : open.length ? t("projects.toneActive") : t("projects.toneQuiet") };
});
const isListening = ref(false);
const speechStatus = ref("");
const openWhisprAvailable = ref(false);
const awaitingOpenWhisprTranscript = ref(false);
const mainWindowFocused = ref(true);
const activeTerminalId = ref("");
const piperSpeaking = ref(false);
const speakingMessageId = ref<string | null>(null);
const widgetChips: Array<{ label: MessageKey; text: MessageKey }> = [
  { label: "chat.chipDay", text: "wire.chipDay" },
  { label: "chat.chipDirty", text: "wire.chipDirty" },
  { label: "chat.chipPending", text: "wire.chipPending" }
];
function sendQuick(text: string) {
  draft.value = text;
  void send();
}

const welcomeMessages = [
  { heading: "chat.welcome1Heading", body: "chat.welcome1Body" },
  { heading: "chat.welcome2Heading", body: "chat.welcome2Body" },
  { heading: "chat.welcome3Heading", body: "chat.welcome3Body" },
  { heading: "chat.welcome4Heading", body: "chat.welcome4Body" }
] as const;
const welcomeMessage = ref(welcomeMessages[Math.floor(Math.random() * welcomeMessages.length)] ?? welcomeMessages[0]);
const welcomeSpeechStorageKey = "lumard:welcome-spoken:v1";
let speechRecognition: SpeechRecognitionLike | undefined;
let openWhisprDraftBefore = "";
let openWhisprTranscriptTimeout: number | undefined;
let openWhisprAutoSendTimeout: number | undefined;
let currentSpeechAudio: HTMLAudioElement | undefined;
const navItems = computed<NavItem[]>(() => [
  { key: "today", icon: "icon-[lucide--sun]", count: pendingConfirmations.value.length, urgent: true },
  { key: "agents", icon: "icon-[lucide--activity]" },
  { key: "chats", icon: "icon-[lucide--message-square]" },
  { key: "tasks", icon: "icon-[lucide--list-checks]", count: todayStats.value.open },
  { key: "projects", icon: "icon-[lucide--folder]" },
  { key: "focus", icon: "icon-[lucide--target]" },
  { key: "routines", icon: "icon-[lucide--repeat]" },
  { key: "review", icon: "icon-[lucide--clipboard-check]" },
  { key: "infra", icon: "icon-[lucide--server]" },
  { key: "terminal", icon: "icon-[lucide--square-terminal]" }
]);
const pageTitle = computed(() => {
  if (activeNav.value === "today") {
    const label = new Intl.DateTimeFormat(intlLocale.value, { weekday: "long", day: "numeric", month: "long" }).format(new Date()).replace("-feira", "");
    return label.charAt(0).toUpperCase() + label.slice(1);
  }
  if (activeNav.value === "chats") return chatTitle(session.value?.title ?? untitledChat);
  if (activeNav.value === "projects") return activeProject.value?.name ?? t("nav.projects");
  return t(`nav.${activeNav.value}`);
});
const settingsTabs: Array<{ key: string; label: MessageKey; icon: string }> = [
  { key: "preferencias", label: "settings.preferences", icon: "icon-[lucide--sliders-horizontal]" },
  { key: "memoria", label: "settings.memory", icon: "icon-[lucide--brain]" },
  { key: "auditoria", label: "settings.audit", icon: "icon-[lucide--clipboard-list]" },
  { key: "conexoes", label: "settings.connections", icon: "icon-[lucide--plug]" },
  { key: "uso", label: "settings.usage", icon: "icon-[lucide--gauge]" },
  { key: "capacidades", label: "settings.capabilities", icon: "icon-[lucide--wand-sparkles]" }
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
  catch (error: unknown) { pageError.value = error instanceof Error ? error.message : t("today.cancelReminderFailed"); }
  await loadToday();
}

async function deleteTurn(id: string) {
  if (!(await confirmDialog({ title: t("chat.deleteMessageTitle"), message: t("chat.deleteMessageText"), confirmLabel: t("common.delete"), danger: true }))) return;
  try { await request(`/v1/messages/${id}`, { method: "DELETE" }); }
  catch (error: unknown) { pageError.value = error instanceof Error ? error.message : t("chat.deleteMessageFailed"); }
  await loadToday();
}

async function rateMessage(message: Message, verdict: "useful" | "incorrect") {
  try {
    await request(`/v1/messages/${encodeURIComponent(message.id)}/feedback`, { method: "PUT", body: JSON.stringify({ verdict }) });
    message.feedback = verdict;
    if (settingsTab.value === "auditoria") await loadActivityStats();
  } catch (error: unknown) {
    pageError.value = error instanceof Error ? error.message : t("chat.rateFailed");
  }
}

async function rejectFromToday(id: string) {
  await rejectPendingAction(id);
  await loadToday();
}

const hudOpen = ref(false);
const { items: hudTerminals, dismiss: dismissHudTerminal } = useTerminalHud(() => localControl.value && !isLauncher.value);
const floatingHudTerminals = computed(() => {
  if (activeNav.value !== "chats") return hudTerminals.value;
  const inline = new Set(sessionTerminals.value.map((item) => item.id));
  return hudTerminals.value.filter((item) => !inline.has(item.id));
});
const { earState, followUp: earFollowUp, levels: earLevels, panel: earPanel, caption: earCaption, lastSeen: earLastSeen, clock: earClock, connect: connectEarState, disconnect: disconnectEarState } = useEarState();
const launcherExpanded = computed(() => Boolean(earCaption.value));
const launcherSize = computed(() => (launcherExpanded.value ? "wide" : "compact"));
const { language } = useLanguage();
watch([nativeWindowLabel, language], ([label, next]) => {
  if (label === "main") void invoke("set_language", { language: next }).catch(() => undefined);
});
watch(launcherSize, (size, previous) => {
  if (!isLauncher.value || size === previous) return;
  void invoke("set_launcher_size", { mode: size }).catch(() => undefined);
});
const earStateLabel = computed(() => earFollowUp.value && earState.value === "listening" ? t("voice.followUp") : ({ idle: t("voice.sayLumard"), listening: t("voice.listeningEllipsis"), thinking: t("chat.thinking"), speaking: t("sitrep.speaking"), muted: t("voice.muted") })[earState.value]);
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
  if (thinking.value) return thinkingStep.value === "chat.thinking" ? "thinking" : "tool";
  return draft.value.trim() ? "typing" : "idle";
});
const sidebarMood = computed<EleMood>(() => (pendingConfirmations.value.length ? "alert" : chatEleBase.value));
const chatEleBase = computed<EleMood>(() => {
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
  offline: t("voice.earOffline"),
  muted: t("voice.muted"),
  idle: t("voice.sayLumardShort"),
  listening: t("voice.hearingYou"),
  thinking: t("chat.thinking"),
  responding: t("voice.responding"),
  speaking: t("sitrep.speaking")
}[voiceStage.value]));
const voiceCaption = computed(() => streaming.value || earCaption.value);
const voiceStageHint = computed(() => {
  if (!earOnline.value) return t("voice.earDownHint");
  if (earState.value === "muted") return t("voice.mutedHint");
  if (earFollowUp.value && earState.value === "listening") return t("voice.followUpHint");
  return t("voice.stageHint");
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
const todayLabel = computed(() => new Intl.DateTimeFormat(intlLocale.value, { weekday: "long", day: "numeric", month: "long" }).format(new Date()));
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
  return t("common.dateRange", { start: new Intl.DateTimeFormat(intlLocale.value, { day: "2-digit", month: "short" }).format(range.start).replace(".", ""), end: new Intl.DateTimeFormat(intlLocale.value, { day: "2-digit", month: "short" }).format(range.end).replace(".", "") });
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
  ele.touch();
  if (!awaitingOpenWhisprTranscript.value || value === openWhisprDraftBefore) return;
  if (openWhisprTranscriptTimeout !== undefined) window.clearTimeout(openWhisprTranscriptTimeout);
  if (openWhisprAutoSendTimeout !== undefined) window.clearTimeout(openWhisprAutoSendTimeout);
  speechStatus.value = voiceReplies.value ? t("dictation.receivedSending") : t("dictation.received");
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
  return new Intl.DateTimeFormat(intlLocale.value, { day: "2-digit", month: "2-digit" }).format(new Date(value));
}

function goStamp(message: Message): Confirmation | null {
  return confirmationForMessage(message.content, message.createdAt, confirmations.value);
}

function sessionDate(value: string): string {
  return new Intl.DateTimeFormat(intlLocale.value, { day: "2-digit", month: "short" }).format(new Date(value));
}
async function sendEarCommand(command: "mute" | "unmute" | "listen") {
  try { await request("/v1/voice/command", { method: "POST", body: JSON.stringify({ command }) }); }
  catch (error: unknown) { speechStatus.value = error instanceof Error ? error.message : t("voice.earFailed"); }
}

function toggleEarMute() {
  void sendEarCommand(earState.value === "muted" ? "unmute" : "mute");
}

async function toggleDictation() {
  if (voiceReplies.value) { speechStatus.value = t("dictation.voiceModeBlocks"); return; }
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
        speechStatus.value = t("dictation.openWhisprListening");
      } else {
        awaitingOpenWhisprTranscript.value = true;
        speechStatus.value = t("dictation.openWhisprTranscribing");
        openWhisprTranscriptTimeout = window.setTimeout(() => {
          awaitingOpenWhisprTranscript.value = false;
          openWhisprTranscriptTimeout = undefined;
          if (speechStatus.value === t("dictation.openWhisprTranscribing")) speechStatus.value = t("dictation.neverArrived");
        }, 45_000);
      }
    } catch (error: unknown) {
      if (!wasListening) isListening.value = false;
      speechStatus.value = error instanceof Error ? error.message : t("dictation.openWhisprFailed");
    }
    return;
  }
  if (isListening.value) { speechRecognition?.stop(); return; }
  const speechWindow = window as Window & { SpeechRecognition?: SpeechRecognitionConstructor; webkitSpeechRecognition?: SpeechRecognitionConstructor };
  const Recognition = speechWindow.SpeechRecognition ?? speechWindow.webkitSpeechRecognition;
  if (!Recognition) { speechStatus.value = nativeWindowLabel.value ? t("dictation.openWhisprMissing") : t("dictation.unsupported"); return; }
  try {
    const recognition = new Recognition();
    recognition.lang = speechLocale.value;
    recognition.continuous = false;
    recognition.interimResults = false;
    recognition.onresult = (resultEvent) => {
      const transcript = resultEvent.results[resultEvent.results.length - 1]?.[0]?.transcript?.trim();
      if (transcript) {
        draft.value = `${draft.value.trim()}${draft.value.trim() ? " " : ""}${transcript}`;
        if (voiceReplies.value) { speechStatus.value = t("dictation.readySending"); window.setTimeout(() => { void send(); }, 0); }
        else speechStatus.value = t("dictation.inserted");
      }
    };
    recognition.onerror = (errorEvent) => { speechStatus.value = errorEvent.error === "not-allowed" ? t("dictation.permissionDenied") : t("dictation.unavailable", { error: errorEvent.error }); };
    recognition.onend = () => { isListening.value = false; speechRecognition = undefined; };
    speechRecognition = recognition;
    speechStatus.value = t("dictation.usesSystem");
    isListening.value = true;
    recognition.start();
  } catch { speechStatus.value = t("dictation.startFailed"); isListening.value = false; }
}

function speakWithBrowserVoice(content: string, quiet = false) {
  if (!("speechSynthesis" in window) || typeof SpeechSynthesisUtterance === "undefined") { if (!quiet) speechStatus.value = t("voice.outputUnavailable"); return; }
  window.speechSynthesis.cancel();
  const utterance = new SpeechSynthesisUtterance(content);
  utterance.lang = speechLocale.value;
  const nativeVoice = window.speechSynthesis.getVoices().find((voice) => voice.lang.toLowerCase().startsWith(speechLocale.value.slice(0, 2).toLowerCase()));
  if (nativeVoice) utterance.voice = nativeVoice;
  piperSpeaking.value = true;
  const finish = () => { piperSpeaking.value = false; };
  utterance.onerror = () => { if (!quiet) speechStatus.value = t("voice.systemFailed"); finish(); };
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
    audio.onerror = () => { finish(); if (!quiet) speechStatus.value = t("voice.localFallback"); speakWithBrowserVoice(spoken, quiet); };
    await audio.play();
  } catch {
    if (!quiet) speechStatus.value = t("voice.localFallback");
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
    void speakResponse(t(welcomeMessage.value.heading), { quiet: true });
  }, 450);
}

function interruptVoice() {
  if (piperSpeaking.value) { stopSpeaking(); return; }
  if (thinking.value || streaming.value) { void cancel(); return; }
  void sendEarCommand("listen");
}


const ele = useEle();
const topbarNotice = computed(() => (ele.bubble.value === confirmationReactions.pending(pendingConfirmations.value.length).bubble ? "" : ele.bubble.value));
/** Short requests read as the title of their turn; long ones stay at reading size. */
const isHeadline = (message: Message) => message.role === "user" && message.content.length <= 140 && !message.content.includes("\n");
watch(() => pendingConfirmations.value.length, (count, previous) => {
  if (count > previous) ele.react(confirmationReactions.pending(count));
  else if (count < previous) ele.react(confirmationReactions.resolved());
});

// Confirmations and Sessions subscribe to their own slice of this stream.
onCoreEvent((event) => {
  const reaction = reactionForEvent(event);
  if (reaction) ele.react(reaction);
  if (event.type === "project.changed" || (event.type === "tool.completed" && event.payload.tool === "project.update_path")) {
    void loadProjects();
    if (activeProjectId.value) void loadProjectResume(activeProjectId.value);
    return;
  }
  if ((event.type === "project.file_changed" || event.type === "project.commit_created") && event.payload.projectId === activeProjectId.value) void loadProjectResume(activeProjectId.value);
  if (event.type === "focus.updated" && activeProjectId.value) void loadProjectResume(activeProjectId.value);
  if (event.type === "terminal.opened") {
    activeTerminalId.value = String(event.payload.terminalId ?? "");
    activeNav.value = "terminal";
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
    pageError.value = String(event.payload.message ?? t("settings.pullFailedFor", { model }));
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
    await loadConfirmations();
    decisionsRead.value = true;
    await loadSettings();
    await loadLlmProviders();
    await loadProjects();
    await loadGeneralSessions();
    await loadTasks();
    await loadMemories();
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
    if (coreWasUnavailable) activity.value.push(t("sidebar.reconnected"));
    coreWasUnavailable = false;
  } catch (error: unknown) {
    decisionsRead.value = true;
    connected.value = false;
    disconnectEvents();
    if (!coreWasUnavailable) activity.value.push(error instanceof Error ? error.message : t("sidebar.unavailable"));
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
  activity.value.push(t("sidebar.tryingReconnect"));
  try { await initializeCore(); }
  finally { retryingCore.value = false; }
}

function selectNav(item: NavKey) {
  activeNav.value = item;
  pageError.value = "";
  if (item === "today") { void loadTasks(); void loadMemories(); }
  if (item === "chats") void loadGeneralSessions();
  if (item === "tasks") void loadTasks();
  if (item === "review") void loadTasks();
  if (item === "focus") { void loadFocus(); void loadRoutineAlerts(); }
  if (item === "routines") void loadRoutines();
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
  return `${(durationMs / 1000).toLocaleString(intlLocale.value, { maximumFractionDigits: 1 })} s`;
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
  selectNav("tasks");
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
    try { unlistenOpenAgents = await listen("open-agents", () => { settingsOpen.value = false; selectNav("agents"); }); }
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
    <button class="launcher-button" :class="`launcher-${earState}`" type="button" :aria-label="t('widget.openMiniChat', { state: earStateLabel })" :title="t('widget.launcherHint', { state: earStateLabel })" @pointerdown="launcherPointerDown" @pointermove="launcherPointerMove" @pointerup="launcherPointerUp" @pointercancel="launcherPointerUp" @click="launcherClick"><EleCompanion :base="earState" :size="32" :reactive="false" /></button>
  </main>

  <main v-else-if="isWidget" class="widget-shell" :class="{ 'widget-opening': widgetOpening, 'widget-origin-left': widgetExpandOrigin === 'left', 'widget-origin-right': widgetExpandOrigin === 'right' }">
    <header class="widget-header" :title="t('widget.dragHint')" @pointerdown="startWidgetDrag">
      <div class="widget-brand"><BrandMark class="widget-mark" /><div><strong>Lumard</strong><small class="widget-voice" :class="`voice-${voiceStage}`"><i class="widget-voice-dot" aria-hidden="true" />{{ connected ? voiceStageLabel : t("widget.localChat") }}</small></div></div>
      <div class="widget-header-actions"><button type="button" @click="openMainWindow">{{ t("widget.openLumard") }}</button><button class="icon-button" type="button" :aria-label="t('widget.closeMiniChat')" @click="hideWidget"><i class="icon-[lucide--x]" /></button></div>
    </header>
    <WidgetDock :pending="pendingConfirmations" :agents="hudTerminals" @confirm="confirmPendingAction($event)" @reject="rejectPendingAction($event)" @open-app="openMainWindow" />
    <div class="widget-messages">
      <template v-if="!messages.length && !streaming">
        <p class="widget-empty">{{ t(welcomeMessage.heading) }}</p>
        <div class="widget-chips">
          <button v-for="chip in widgetChips" :key="chip.label" type="button" :disabled="!coreReady" @click="sendQuick(t(chip.text))">{{ t(chip.label) }}</button>
        </div>
      </template>
      <p v-if="earCaption" class="widget-caption" aria-live="polite">{{ earCaption }}</p>
      <article v-for="message in messages.slice(-5)" :key="message.id" class="widget-message"><span :class="['role', { 'role-prisma': message.agent === 'prisma' }]" :aria-label="message.agent === 'prisma' ? t('chat.prismaRole') : undefined"><svg v-if="message.agent === 'prisma'" class="prisma-glyph" viewBox="0 0 20 20" aria-hidden="true"><path d="M10 1 19 18H1L10 1Zm0 4.2L4.6 15h10.8L10 5.2Zm0 0V15" /></svg>{{ message.agent === 'prisma' ? 'Prisma' : (message.role === 'user' ? t("chat.you") : 'Lumard') }}</span><MarkdownContent :content="visibleText(message)" /></article>
      <article v-if="streaming" class="widget-message"><span class="role">Lumard</span><MarkdownContent :content="splitQuestions(streaming).text" streaming /></article>
      <article v-if="thinking" class="widget-message thinking-message"><span class="role">Lumard</span><p class="thinking-indicator"><AsciiSpinner />{{ thinkingLabel }}</p></article>
    </div>
    <form class="widget-composer" @submit.prevent="send"><textarea v-model="draft" :placeholder="t('widget.placeholder')" @keydown.enter.exact.prevent="send" /><button type="submit" :aria-label="t('widget.send')" :disabled="!draft.trim() || !coreReady"><i class="icon-[lucide--arrow-up]" /></button></form>
  </main>

  <main v-else class="app-shell">
    <AppSidebar :items="navItems" :active="activeNav" :collapsed="sidebarCollapsed" :local-control="localControl" :connected="connected" :retrying="retryingCore" :mood="sidebarMood" :mascot="!(activeNav === 'today' && pendingConfirmations.length)" @select="selectNav" @toggle="toggleSidebar" @retry="retryCoreConnection" />

    <section class="main-area">
      <ConfigAlert :message="envFileError" />
      <header class="topbar">
        <button v-if="activeNav === 'chats'" type="button" class="tool history-toggle" :aria-label="t('chat.openHistory')" :aria-expanded="historyOpen" @click="historyOpen = !historyOpen"><i class="icon-[lucide--panel-left-open]" aria-hidden="true" /></button>
        <h1 :title="pageTitle">{{ pageTitle }}</h1>
        <p v-if="topbarNotice" class="topbar-notice" :class="{ always: sidebarCollapsed }" :title="topbarNotice" aria-hidden="true">{{ topbarNotice }}</p>
        <button type="button" class="tool" :aria-label="t('topbar.searchLabel')" @click="openCommandPalette"><i class="icon-[lucide--search]" aria-hidden="true" /><span>{{ t("topbar.search") }}</span><kbd>Ctrl K</kbd></button>
        <button v-if="pendingConfirmations.length" type="button" class="tool pending" @click="confirmationsOpen = true"><i class="icon-[lucide--bell]" aria-hidden="true" />{{ pendingConfirmations.length }}<span>{{ pendingConfirmations.length === 1 ? t("topbar.decisionOne") : t("topbar.decisionMany") }}</span></button>
        <button type="button" class="tool" :aria-label="resolvedTheme === 'dark' ? t('topbar.useLight') : t('topbar.useDark')" @click="chooseTheme(resolvedTheme === 'dark' ? 'light' : 'dark')"><i :class="resolvedTheme === 'dark' ? 'icon-[lucide--sun]' : 'icon-[lucide--moon]'" aria-hidden="true" /></button>
        <button type="button" class="tool" :aria-label="t('settings.title')" @click="openSettings('preferencias')"><i class="icon-[lucide--settings]" aria-hidden="true" /></button>
      </header>


      <div v-if="activeNav === 'today'" class="section-view">
        <TodayPage v-if="decisionsRead"
          :open-tasks="todayOpenTasks"
          :completed-today="todayCompletedTasks"
          :projects="projects"
          :task-form="taskForm"
          :task-project-name="taskProjectName"
          :local-control="localControl"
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
          @open-tasks="selectNav('tasks')"
          @open-infra="selectNav('infra')"
          @open-hud="hudOpen = true"
          @open-agents="selectNav('agents')"
          @see-decisions="confirmationsOpen = true"
        />
      </div>

      <div v-else-if="activeNav === 'review'" class="section-view page-view review-view">
        <WeeklyReviewPage
          :week-label="reviewWeekLabel"
          :review-stats="reviewStats"
          :completed-tasks="reviewCompletedTasks"
          :attention-tasks="reviewAttentionTasks"
          :task-project-name="taskProjectName"
          :session-date="sessionDate"
          @open-tasks="selectNav('tasks')"
        />
      </div>

      <div v-else-if="activeNav === 'focus'" class="section-view page-view focus-view">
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

      <div v-else-if="activeNav === 'projects'" class="split-page">
        <aside class="project-index" :aria-label="t('projects.listLabel')">
          <header><h2>{{ t("nav.projects") }}</h2><button type="button" class="action-primary" @click="openNewProject()">{{ t("projects.new") }}</button></header>
          <div class="mission-list">
            <MissionTree :groups="missionTree.groups" :projects="missionTree.projects" :active-project-id="activeProjectId" :collapsed-paths="collapsedGroups" :depth="0" @select="selectProject" @toggle="toggleGroup" @move="moveMission" @rename-project="renameProject" @rename-group="renameGroup" />
            <MissionContextMenu :projects="projects" :collapsed-paths="collapsedGroups" @open="selectProject" @conversation="startProjectConversation" @edit="openEditProject" @delete="deleteProject" @ungroup-project="ungroupProject" @new-in-group="openNewProject" @toggle-group="toggleGroup" @ungroup-folder="ungroupFolder" />
            <p v-if="!projects.length" class="quiet">{{ t("projects.none") }}</p>
          </div>
        </aside>
        <div class="section-view page-view">
        <ProjectDetailPage v-if="activeProject"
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
        <div v-else class="page-empty"><Ele mood="curious" :size="56" /><strong>{{ projects.length ? t("projects.pick") : t("projects.registerFirst") }}</strong><span>{{ projects.length ? t("projects.pickHint") : t("projects.registerHint") }}</span></div>
        </div>
      </div>

      <div v-else-if="activeNav === 'tasks'" class="section-view page-view tasks-view">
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

      <div v-else-if="activeNav === 'routines'" class="section-view page-view">
        <RoutinesPage :routines="routines" :routine-form="routineForm" @save="saveRoutine" @use="useRoutine" @delete="deleteRoutine" @toggle-enabled="toggleRoutineEnabled" @set-schedule="setRoutineSchedule" @set-event-trigger="setRoutineEventTrigger" />
      </div>

      <div v-else-if="activeNav === 'agents'" class="section-view">
        <AgentsPage :local-control="localControl" @open="activeTerminalId = $event; activeNav = 'terminal'" />
      </div>

      <div v-else-if="activeNav === 'infra'" class="section-view page-view infra-view">
        <InfraPage :pending-confirmations="pendingConfirmations" :load-confirmations="loadConfirmations" @confirm="confirmPendingAction($event)" @reject="rejectPendingAction" @review="confirmationsOpen = true" />
      </div>

      <div v-else-if="activeNav === 'terminal'" class="section-view page-view terminal-page">
        <TerminalPanel :core-url="coreUrl" :token="token" :enabled="localControl" :projects="projects" :project-id="activeProjectId" :focus-terminal-id="activeTerminalId" />
      </div>

      <div v-else-if="activeNav === 'chats'" class="split-page">
        <ConversationHistory :sessions="sessions" :active-id="session?.id ?? ''" :selecting="selectingSessions" :selected-ids="selectedSessionIds" :open="historyOpen" @select="openSession($event); historyOpen = false" @check="toggleSessionChecked" @create="newConversation(); historyOpen = false" @delete="deleteSession" @toggle-selecting="toggleSessionSelection" @toggle-all="toggleSelectAllSessions" @delete-selected="deleteSelectedSessions" @close="historyOpen = false" />
        <div class="conversation" :class="{ busy: thinking || Boolean(streaming) }">
          <div class="messages">
            <div v-if="!messages.length && !streaming" class="welcome"><Ele mood="curious" :size="84" talk /><h2>{{ t(welcomeMessage.heading) }}</h2><p>{{ t(welcomeMessage.body) }}</p></div>
            <article v-for="message in messages" :key="message.id" :class="['message', message.role, { headline: isHeadline(message) }]">
              <div class="message-head">
                <span :class="{ prisma: message.agent === 'prisma' }">{{ message.agent === 'prisma' ? t("chat.prismaRole") : message.role === 'user' ? t("chat.you") : 'Lumard' }}</span><time>{{ clockLabel(message.createdAt) }}</time>
                <span class="message-tools">
                  <button type="button" class="icon-button" :aria-label="speakingMessageId === message.id ? t('chat.stopReading') : t('chat.readAloud')" :title="speakingMessageId === message.id ? t('chat.stopReading') : t('chat.readAloud')" @click="toggleSpeakMessage(message)"><i :class="speakingMessageId === message.id ? 'icon-[lucide--square]' : 'icon-[lucide--volume-2]'" /></button>
                  <template v-if="message.role === 'assistant'">
                    <button type="button" class="icon-button" :aria-pressed="message.feedback === 'useful'" :aria-label="t('chat.usefulAnswer')" :title="t('chat.usefulAnswer')" @click="rateMessage(message, 'useful')"><i class="icon-[lucide--thumbs-up]" /></button>
                    <button type="button" class="icon-button" :aria-pressed="message.feedback === 'incorrect'" :aria-label="t('chat.incorrectAnswer')" :title="t('chat.incorrectAnswer')" @click="rateMessage(message, 'incorrect')"><i class="icon-[lucide--thumbs-down]" /></button>
                  </template>
                </span>
              </div>
              <div v-if="message.attachments?.length" class="chat-image-attachments"><img v-for="attachment in message.attachments" :key="`${message.id}-${attachment.fileName}`" :src="attachment.data" :alt="attachment.fileName" loading="lazy" /></div>
              <MarkdownContent :content="visibleText(message)" />
              <template v-if="message.role === 'assistant' && goStamp(message)">
                <DecisionBand v-if="goStamp(message)?.status === 'pending'" compact :pending="[goStamp(message)!]" @confirm="confirmFromToday($event)" @reject="rejectFromToday($event)" />
                <p v-else :class="['message-decision', goStamp(message)?.status]"><code>{{ goStamp(message)?.toolName }}</code><b>{{ goStamp(message)?.status === 'confirmed' ? t("decision.approvedAt", { time: clockLabel(goStamp(message)?.confirmedAt) }) : goStamp(message)?.status === 'rejected' ? t("decision.rejectedAt", { time: clockLabel(goStamp(message)?.rejectedAt) }) : t("decision.expiredNothing") }}</b></p>
              </template>
              <div :id="`generated-media-slot-${message.id}`" class="generated-media-slot" />
              <small v-if="message.provider" class="message-source">{{ message.provider }}, {{ message.model }}<template v-if="message.modelDurationMs != null && message.turnDurationMs != null">{{ t("chat.thoughtAndAnswered", { thinking: formatResponseDuration(message.modelDurationMs), total: formatResponseDuration(message.turnDurationMs) }) }}</template><template v-else-if="message.turnDurationMs != null">{{ t("chat.answeredIn", { total: formatResponseDuration(message.turnDurationMs) }) }}</template></small>
            </article>
            <GeneratedMediaPanel v-if="session" :session-id="session.id" :messages="messages" @generating-change="generatingMedia = $event" />
            <article v-if="streaming" class="message assistant"><div class="message-head"><span>{{ activeAgent === 'prisma' ? 'Prisma' : 'Lumard' }}</span></div><MarkdownContent :content="splitQuestions(streaming).text" streaming /></article>
            <div v-if="thinking" class="thinking" role="status"><EleCompanion :base="chatEleBase" :size="56" side="right" /><p>{{ thinkingLabel }}</p></div>
            <div v-for="item in sessionFinishedAgents" :key="`done-${item.terminalId}`" class="agent-finished"><span><i class="icon-[lucide--flag]" /> {{ t("chat.agentFinishedOffer", { title: item.title, outcome: item.reason === 'exited' ? t("chat.agentExited") : t("chat.agentIdle") }) }}</span><button type="button" class="panel-action primary-action" @click="summarizeFinishedAgent(item)">{{ t("chat.summarize") }}</button><button type="button" class="panel-action" @click="dismissFinishedAgent(item.terminalId)">{{ t("common.dismiss") }}</button></div>
            <LiveTerminal v-for="item in sessionTerminals" :key="item.id" :core-url="coreUrl" :token="token" :terminal-id="item.id" :title="item.title" @dismiss="dismissAgentTerminal(item.id)" @open-in-terminal="activeTerminalId = item.id; activeNav = 'terminal'" />
          </div>
          <div v-if="pendingImageAttachments.length" class="chat-image-preview-list"><div v-for="attachment in pendingImageAttachments" :key="attachment.id" class="chat-image-preview"><button type="button" class="chat-image-expand" :aria-label="t('chat.enlargeNamed', { name: attachment.name })" @click="expandedImageUrl = attachment.previewUrl"><img :src="attachment.previewUrl" :alt="attachment.name" /></button><span><strong>{{ attachment.name }}</strong><small>{{ formatBytes(attachment.sizeBytes) }}</small></span><button type="button" :aria-label="t('common.removeNamed', { name: attachment.name })" :title="t('chat.removeImage')" @click="removeChatImageAttachment(attachment.id); expandedImageUrl = null"><i class="icon-[lucide--x]" /></button></div></div>
          <div v-if="expandedImageUrl" class="chat-capture-overlay" role="dialog" aria-modal="true" :aria-label="t('chat.capturePreview')" @click.self="expandedImageUrl = null"><div class="chat-capture-dialog"><button type="button" :aria-label="t('chat.closePreview')" @click="expandedImageUrl = null"><i class="icon-[lucide--x]" /></button><img :src="expandedImageUrl" :alt="t('chat.capturePreviewAlt')" /></div></div>
          <QuestionDock v-if="pendingQuestions" :key="pendingQuestions.id" :questions="pendingQuestions.questions" @submit="answerQuestions" @dismiss="dismissedQuestionsId = pendingQuestions.id" />
          <div v-if="pendingSkill" class="attachment-chips"><span><i class="icon-[lucide--wand-sparkles]" />{{ pendingSkill.name }}<button type="button" :aria-label="t('chat.removeSkill', { name: pendingSkill.name })" @click="clearSkill"><i class="icon-[lucide--x]" /></button></span></div>
          <div v-if="pendingAttachments.length" class="attachment-chips"><span v-for="attachment in pendingAttachments" :key="attachment.id"><i class="icon-[lucide--file-text]" />{{ attachment.name }}<small v-if="attachment.truncated">{{ t("chat.excerpt") }}</small><button type="button" :aria-label="t('common.removeNamed', { name: attachment.name })" @click="removeAttachment(attachment.id)"><i class="icon-[lucide--x]" /></button></span></div>
          <form class="composer" :class="{ busy: thinking || Boolean(streaming) }" @submit.prevent="send" @dragover.prevent @drop.prevent="handleChatDrop">
            <div class="composer-row">
              <textarea v-model="draft" rows="1" :aria-label="t('routineAlerts.message')" :placeholder="t('chat.placeholder')" @paste="handleChatPaste" @keydown.enter.exact.prevent="send" />
              <button v-if="streaming || thinking" type="button" class="action-secondary" @click="cancel">{{ t("voice.interrupt") }}</button>
              <button type="submit" class="action-primary" :disabled="(!draft.trim() && !pendingAttachments.length && !pendingImageAttachments.length) || !coreReady || readingAttachments">{{ t("common.send") }}</button>
            </div>
            <div class="composer-options">
              <label>{{ t("common.project") }}<select :value="session?.projectId ?? selectedProjectId" @change="selectedProjectId = ($event.target as HTMLSelectElement).value; void changeProjectContext()"><option value="">{{ t("common.noProject") }}</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
              <span class="model-option">{{ t("common.model") }}<ModelSelect :aria-label="t('common.model')" v-model="selectedModelOption" :options="modelOptions" :disabled="!modelOptions.length" :placeholder="t('models.noneConnected')" /></span>
              <label>{{ t("chat.mode") }}<select v-model="mode"><option value="auto">Auto</option><option value="private">{{ t("modes.private") }}</option><option value="fast">{{ t("modes.fast") }}</option><option value="think">{{ t("modes.think") }}</option></select></label>
              <span class="composer-status" role="status">{{ speechStatus || (readingAttachments ? t("chat.readingAttachments") : "") }}</span>
              <div class="attachment-menu-wrap"><button class="option" type="button" :aria-expanded="showPlusMenu" @click="toggleAttachmentMenu"><i class="icon-[lucide--paperclip]" aria-hidden="true" />{{ t("chat.attach") }}</button><div v-if="showPlusMenu" class="attachment-menu"><button type="button" @click="attachmentsInput?.click(); showPlusMenu = false"><i class="icon-[lucide--paperclip]" /> {{ t("chat.attachFile") }}</button><button type="button" @click="captureChatScreenRegion"><i class="icon-[lucide--crop]" /> {{ t("chat.captureRegion") }}</button><button v-if="!skillsMenuOpen" type="button" @click="openSkillsMenu"><i class="icon-[lucide--wand-sparkles]" /> {{ t("chat.skills") }} <small><i class="icon-[lucide--chevron-right]" /></small></button><template v-else><input v-model="skillQuery" class="skill-search" type="search" :placeholder="t('chat.searchSkillPlaceholder')" :aria-label="t('chat.searchSkill')" @input="onSkillQueryInput"><div class="skill-list"><button v-for="skill in skillOptions" :key="skill.name" type="button" :title="skill.description" @click="chooseSkill(skill)"><span>{{ skill.name }}</span><small v-if="!skill.trusted">{{ t("chat.externalSkill") }}</small></button><p v-if="!skillOptions.length" class="skill-empty">{{ t("chat.noSkills") }}</p></div></template></div><input ref="attachmentsInput" class="visually-hidden" type="file" multiple accept="image/*,.txt,.md,.markdown,.json,.csv,.yaml,.yml,.toml,.xml,.html,.css,.js,.jsx,.ts,.tsx,.vue,.py,.rs,.go,.sql,.sh,.log,text/*" @change="onChatFilesSelected" /></div>
              <button class="option" :class="{ listening: isListening }" type="button" :disabled="voiceReplies" :title="voiceReplies ? t('dictation.voiceModeBlocksHint') : undefined" @click="toggleDictation"><i :class="isListening ? 'icon-[lucide--square]' : 'icon-[lucide--mic]'" aria-hidden="true" />{{ isListening ? t("dictation.stop") : t("dictation.start") }}</button>
              <button class="option" type="button" :aria-pressed="voiceReplies" :title="t('chat.voiceHint')" @click="toggleVoiceReplies"><i class="icon-[lucide--headset]" aria-hidden="true" />{{ t("chat.voice") }}</button>
              <button class="option" type="button" :aria-pressed="showActivity" @click="showActivity = !showActivity"><i class="icon-[lucide--activity]" aria-hidden="true" />{{ t("chat.activity") }}</button>
            </div>
          </form>
        </div>
        <aside v-if="showActivity" class="activity ruled" :aria-label="t('chat.liveActivity')"><header><h2>{{ t("chat.activity") }}</h2><button type="button" class="icon-button" :aria-label="t('chat.closeActivity')" @click="showActivity = false"><i class="icon-[lucide--x]" /></button></header><p v-if="!activity.length" class="quiet">{{ t("chat.noActivity") }}</p><p v-for="(item, index) in activity" :key="index">{{ item }}</p></aside>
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
          <div class="settings-sidebar-top"><button class="icon-button" type="button" :aria-label="t('common.close')" @click="closeSettings"><i class="icon-[lucide--x]" /></button><h2>{{ t("settings.title") }}</h2></div>
          <nav class="settings-nav">
            <button v-for="tab in settingsTabs" :key="tab.key" type="button" :class="['settings-nav-item', { active: settingsTab === tab.key }]" @click="openSettings(tab.key)"><i :class="tab.icon" />{{ t(tab.label) }}</button>
          </nav>
        </aside>
        <div class="settings-modal-body">
          <p v-if="pageError" class="page-error">{{ pageError }}</p>

          <template v-if="settingsTab === 'preferencias'">
            <div class="section-heading"><h1>{{ t("settings.preferences") }}</h1><p>{{ t("settings.preferencesIntro") }}</p></div>
            <section class="settings-section"><div><h2>{{ t("settings.theme") }}</h2><p>{{ t("settings.themeHint") }}</p></div><select :value="uiPreferences.theme" :aria-label="t('settings.theme')" @change="onThemeChange"><option value="system">{{ t("settings.themeSystem") }}</option><option value="light">{{ t("settings.themeLight") }}</option><option value="dark">{{ t("settings.themeDark") }}</option></select></section>
            <section class="settings-section"><div><h2>{{ t("settings.language") }}</h2><p>{{ t("settings.languageHint") }}</p></div><select :value="uiPreferences.language" :aria-label="t('settings.language')" @change="onLanguageChange"><option value="en">English</option><option value="pt-BR">Português</option></select></section>
            <section class="settings-section"><div><h2>{{ t("settings.defaultMode") }}</h2><p>{{ t("settings.defaultModeHint") }}</p></div><select class="select select-bordered" :value="uiPreferences.defaultMode" @change="onDefaultModeChange"><option value="auto">Auto</option><option value="private">{{ t("modes.private") }}</option><option value="fast">{{ t("modes.fast") }}</option><option value="think">{{ t("modes.think") }}</option></select></section>
            <section class="settings-section"><div><h2>{{ t("settings.voiceMode") }}</h2><p>{{ t("settings.voiceModeHint") }}</p></div><button type="button" :class="['toggle-control', { on: voiceReplies }]" :aria-pressed="voiceReplies" @click="toggleVoiceReplies"><span /></button></section>
            <section class="settings-section"><div><h2>{{ t("settings.openWhispr") }}</h2><p>{{ t("settings.openWhisprHint") }}</p></div><span class="provider-status" :class="{ configured: openWhisprAvailable }">{{ openWhisprAvailable ? t("terminal.connected") : nativeWindowLabel ? t("settings.notDetected") : t("settings.browser") }}</span></section>
            <section class="settings-section"><div><h2>{{ t("settings.localControl") }}</h2><p>{{ t("settings.localControlHint") }}</p></div><button type="button" :class="['toggle-control', { on: localControl }]" :aria-pressed="localControl" @click="toggleLocalControl"><span /></button></section>
            <section class="settings-section"><div><h2>{{ t("settings.notifications") }}</h2><p>{{ t("settings.notificationsHint") }}</p></div><button type="button" :class="['toggle-control', { on: systemNotifications }]" :aria-pressed="systemNotifications" @click="toggleSystemNotifications"><span /></button></section>
            <section class="settings-section"><div><h2>{{ t("settings.webSearch") }}</h2><p>{{ internetSearchConfigured ? t("settings.webSearchOn") : t("settings.webSearchOff") }}</p></div><span class="provider-status" :class="{ configured: internetSearchConfigured }">{{ internetSearchConfigured ? t("integrations.configured") : t("settings.webSearchDisabled") }}</span></section>
            <div class="note-panel"><i class="icon-[lucide--mic]" /><p>{{ t("settings.dictationNote") }}</p></div>
          </template>

          <template v-else-if="settingsTab === 'memoria'">
            <MemoriesPanel :memories="memories" :memory-form="memoryForm" :edit-form="editForm" :editing-memory-id="editingMemoryId" :focused-memory-id="focusedMemoryId" :session-date="sessionDate" @save="saveMemory" @edit="beginEdit" @cancel-edit="cancelEdit" @update="updateMemory" @delete="deleteMemory" />
          </template>

          <template v-else-if="settingsTab === 'auditoria'">
            <div class="section-heading page-heading"><div><h1>{{ t("settings.audit") }}</h1><p>{{ t("audit.intro") }}</p></div><button class="panel-action" type="button" @click="loadActivity(); loadActivityStats()"><i class="icon-[lucide--refresh-cw]" /> {{ t("common.refresh") }}</button></div>
            <div v-if="activityStats" class="activity-stats-grid">
              <article class="activity-stat-tile"><span class="activity-stat-value">{{ formatCount(activityStats.totalCalls) }}</span><span class="activity-stat-label">{{ t("audit.callsIn", { days: activityStats.rangeDays }) }}</span></article>
              <article class="activity-stat-tile"><span class="activity-stat-value">{{ formatCount(activityStats.completed) }}</span><span class="activity-stat-label">{{ t("projects.completed") }}</span></article>
              <article class="activity-stat-tile" :class="{ 'activity-stat-warning': activityStats.failed > 0 }"><span class="activity-stat-value">{{ formatCount(activityStats.failed) }}</span><span class="activity-stat-label">{{ t("audit.failedCount") }}</span></article>
              <article class="activity-stat-tile" :class="{ 'activity-stat-warning': activityStats.pendingConfirmations > 0 }"><span class="activity-stat-value">{{ formatCount(activityStats.pendingConfirmations) }}</span><span class="activity-stat-label">{{ t("audit.pendingConfirmations") }}</span></article>
            </div>
            <div v-if="activityStats && activityStats.byTool.length" class="activity-breakdown"><h3>{{ t("audit.topTools") }}</h3><ul><li v-for="tool in activityStats.byTool" :key="tool.toolName"><strong>{{ tool.toolName }}</strong><span>{{ tool.count }}{{ tool.failed ? t("audit.failures", { count: tool.failed }) : '' }}</span></li></ul></div>
            <ModelComparisons v-if="activityStats" :rows="activityStats.byRequestType" />
            <div v-if="activityStats?.recentTraces.length" class="activity-breakdown activity-traces"><h3>{{ t("audit.recentTurns") }}</h3><article v-for="trace in activityStats.recentTraces" :key="trace.turnId"><div><strong>{{ trace.requestType ?? t("audit.answer") }} · {{ trace.channel ?? t("audit.unknownChannel") }}</strong><span>{{ trace.provider ?? t("audit.unknownProvider") }} · {{ trace.model ?? t("audit.unknownModel") }} · {{ trace.turnDurationMs === null ? t("audit.noDuration") : `${(trace.turnDurationMs / 1000).toFixed(1)} s` }}</span></div><small>{{ activityDate(trace.startedAt) }} · {{ trace.requestedMode ?? t("audit.noMode") }} → {{ trace.resolvedMode ?? t("audit.noMode") }}<template v-if="trace.feedback">{{ t("audit.vote", { feedback: trace.feedback }) }}</template></small><ul v-if="trace.tools.length"><li v-for="(tool, index) in trace.tools" :key="`${trace.turnId}:${index}`"><strong>{{ tool.name }}</strong><span>{{ tool.status }}<template v-if="tool.durationMs !== null"> · {{ tool.durationMs }} ms</template></span></li></ul><small v-else>{{ t("audit.noToolCalls") }}</small></article></div>
            <div v-if="activityStats && activityStats.byModel.length" class="activity-breakdown"><h3>{{ t("audit.byModel") }}</h3><ul><li v-for="model in activityStats.byModel" :key="`${model.provider}:${model.model}`"><strong>{{ model.provider }} · {{ model.model }}</strong><span>{{ t("audit.modelLine", { replies: model.replies, useful: model.useful, incorrect: model.incorrect, ms: Math.round(model.durationMs / Math.max(model.llmCalls, 1)) }) }}</span></li></ul></div>
            <div v-if="activityStats && activityStats.recentFailures.length" class="activity-breakdown"><h3>{{ t("audit.recentFailures") }}</h3><ul><li v-for="failure in activityStats.recentFailures" :key="failure.id"><strong>{{ failure.toolName }}</strong><span>{{ failure.summary ?? t("audit.noDetail") }}</span><small>{{ activityDate(failure.startedAt) }}</small></li></ul></div>
            <div v-if="activityEntries.length" class="activity-timeline"><article v-for="entry in activityEntries" :key="entry.id"><span class="activity-record-icon"><i :class="[entry.kind === 'tool' ? 'icon-[lucide--wrench]' : 'icon-[lucide--zap]']" /></span><div class="activity-record-copy"><div><strong>{{ entry.title }}</strong><span class="activity-state" :class="entry.status">{{ entry.status }}</span></div><p v-if="entry.detail">{{ entry.detail }}</p><small>{{ activityDate(entry.createdAt) }}</small></div></article></div>
            <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" /><strong>{{ t("audit.empty") }}</strong><span>{{ t("audit.emptyHint") }}</span></div>
          </template>

          <template v-else-if="settingsTab === 'conexoes'">
            <div class="section-heading page-heading"><div><h1>{{ t("settings.connections") }}</h1><p>{{ t("connections.intro") }}</p></div><button class="panel-action" type="button" @click="refreshConnections"><i class="icon-[lucide--refresh-cw]" /> {{ t("connections.discover") }}</button></div>
            <IntegrationsPanel />
            <div class="connection-selection"><label>{{ t("connections.activeModel") }}<ModelSelect v-model="selectedModelOption" :options="modelOptions" :disabled="!modelOptions.length" :placeholder="t('connections.noModels')" /></label><span v-if="selectedProvider" class="connection-current"><i class="icon-[lucide--circle-check]" /> {{ selectedProvider.label }} · {{ selectedModel }}</span></div>
            <div class="connection-list">
              <article v-for="provider in llmProviders" :key="provider.id" class="connection-card">
                <div class="connection-card-heading"><span class="connection-symbol"><i :class="provider.kind === 'ollama' ? 'icon-[lucide--monitor]' : 'icon-[lucide--cloud]'" /></span><div><h2>{{ provider.label }}</h2><small>{{ provider.kind === 'ollama' ? t("connections.localModel") : t("connections.remoteProvider") }}</small><small class="environment-name">{{ providerEnvironmentName(provider.id) }}</small></div><span class="provider-status" :class="{ configured: provider.configured }">{{ provider.configured ? t("terminal.connected") : t("connections.notConfigured") }}</span></div>
                <div v-if="provider.models.length" class="model-list">
                  <span v-for="modelName in provider.models" :key="modelName" :class="['model-pill', { selected: selectedProviderId === provider.id && selectedModel === modelName }]">
                    <button type="button" class="model-pill-select" :disabled="!modelSelectable(modelName)" @click="selectedModelOption = `${provider.id}:${modelName}`"><i class="icon-[lucide--cpu]" />{{ modelName }}<small class="model-purpose" :title="modelPurpose(modelName).detail">{{ modelPurpose(modelName).label }}</small></button>
                    <button v-if="provider.kind === 'ollama'" type="button" class="model-pill-remove" :title="t('settings.deleteModelTitle')" :disabled="ollamaDeleting[modelName]" @click.stop="deleteOllamaModel(modelName)"><i :class="ollamaDeleting[modelName] ? 'icon-[lucide--loader-circle] spin' : 'icon-[lucide--trash-2]'" /></button>
                  </span>
                </div>
                <p v-else class="empty-hint">{{ provider.configured ? t("connections.noModelsFound") : t("connections.configureHint") }}</p>
                <div v-if="provider.kind === 'ollama'" class="ollama-manage">
                  <div v-for="(pull, name) in ollamaPulls" :key="name" class="ollama-pull-progress"><span>{{ t("connections.downloading", { name, status: pull.status }) }}</span><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: pull.percent + '%' }" /></div></div>
                  <form class="ollama-pull-form" @submit.prevent="pullOllamaModel"><input v-model="ollamaPullName" type="text" :placeholder="t('connections.pullPlaceholder')" /><button type="submit" :disabled="!ollamaPullName.trim()"><i class="icon-[lucide--download]" /> {{ t("connections.download") }}</button></form>
                </div>
              </article>
            </div>
            <article class="connection-card search-connection"><div class="connection-card-heading"><span class="connection-symbol"><i class="icon-[lucide--search]" /></span><div><h2>{{ t("connections.webSearch") }}</h2><small>{{ t("connections.webSearchHint") }}</small><small class="environment-name">CHROMIUM_PATH</small></div><span class="provider-status" :class="{ configured: internetSearchConfigured }">{{ internetSearchConfigured ? t("terminal.connected") : t("connections.notConfigured") }}</span></div><p class="empty-hint">{{ internetSearchConfigured ? t("connections.webSearchPrivate") : t("connections.webSearchInstall") }}</p></article>
            <div class="note-panel"><i class="icon-[lucide--lock]" /><p>{{ t("connections.credentialsNote") }}</p></div>
          </template>

          <template v-else-if="settingsTab === 'uso'">
            <div class="section-heading page-heading"><div><h1>{{ t("settings.usage") }}</h1><p>{{ t("usage.intro") }}</p></div><button class="panel-action" type="button" @click="refreshConnections"><i class="icon-[lucide--refresh-cw]" /> {{ t("common.refresh") }}</button></div>
            <div class="usage-list">
              <article v-for="provider in llmProviders" :key="provider.id" class="usage-card">
                <div class="usage-card-heading"><span class="connection-symbol"><i :class="provider.kind === 'ollama' ? 'icon-[lucide--monitor]' : 'icon-[lucide--cloud]'" /></span><div><h2>{{ provider.label }}</h2><small v-if="provider.usage">{{ t("usage.lastCheck", { date: activityDate(provider.usage.capturedAt) }) }}</small></div></div>
                <p v-if="provider.kind === 'ollama'" class="empty-hint">{{ t("usage.local") }}</p>
                <p v-else-if="!provider.configured" class="empty-hint">{{ t("usage.notConfigured") }}</p>
                <p v-else-if="!provider.usage" class="empty-hint">{{ t("usage.noData") }}</p>
                <div v-else class="usage-bars">
                  <div v-if="provider.usage.requestsLimit !== undefined" class="usage-bar"><div class="usage-bar-label"><span>{{ t("usage.requests") }}</span><span>{{ formatCount(provider.usage.requestsRemaining) }} / {{ formatCount(provider.usage.requestsLimit) }}</span></div><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: usagePercent(provider.usage.requestsRemaining, provider.usage.requestsLimit) + '%' }" /></div></div>
                  <div v-if="provider.usage.tokensLimit !== undefined" class="usage-bar"><div class="usage-bar-label"><span>Tokens</span><span>{{ formatCount(provider.usage.tokensRemaining) }} / {{ formatCount(provider.usage.tokensLimit) }}</span></div><div class="usage-bar-track"><div class="usage-bar-fill" :style="{ width: usagePercent(provider.usage.tokensRemaining, provider.usage.tokensLimit) + '%' }" /></div></div>
                  <p v-if="provider.usage.requestsLimit === undefined && provider.usage.tokensLimit === undefined" class="empty-hint">{{ t("usage.noHeaders") }}</p>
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

    <aside v-if="floatingHudTerminals.length && activeNav !== 'terminal' && !isWidget && !isLauncher" class="agent-hud-stack" :aria-label="t('hud.runningAgents')">
      <AgentHud v-for="item in floatingHudTerminals" :key="item.id" :core-url="coreUrl" :token="token" :item="item" @open="activeTerminalId = item.id; activeNav = 'terminal'; closeVoiceStage()" @dismiss="dismissHudTerminal(item.id)" />
    </aside>
    <VoiceStage v-if="voiceStageOpen" :stage="voiceStage" :label="voiceStageLabel" :caption="voiceCaption" :hint="voiceStageHint" :levels="earLevels" :panel="earPanel" :ear-online="earOnline" :can-mute="voiceOverlayOpen" @close="closeVoiceStage" @mute="toggleEarMute" @interrupt="interruptVoice" />

    <ConfirmDialog />
  </main>
</template>
