import { t, type MessageKey } from "../i18n/index.js";
import { chatTitle, untitledChat } from "../lib/chatTitle.js";
import type { NavKey } from "../lib/nav.js";
import { computed, ref, type Ref } from "vue";
import type { Message, Session } from "@lumard/contracts";
import { modelPurpose } from "../lib/modelPurpose.js";
import { request } from "../lib/api.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";
import { fileToDataUrl } from "../lib/files.js";
import { draft } from "../lib/draft.js";
import type { ChatImageAttachment, ChatTextAttachment } from "./useChatAttachments.js";
import { useCoreEvents } from "./useCoreEvents.js";

type ChatMode = "auto" | "private" | "fast" | "think";
export type SessionAction = { id: string; toolName: string; risk: string; status: "running" | "completed" | "failed"; summary: string | null; startedAt: string; finishedAt: string | null };

export interface UseSessionsDeps {
  selectedProviderId: Ref<string>;
  selectedModel: Ref<string>;
  showPlusMenu: Ref<boolean>;
  pendingAttachments: Ref<ChatTextAttachment[]>;
  pendingImageAttachments: Ref<ChatImageAttachment[]>;
  buildMessageContent: () => string;
  clearChatImageAttachments: () => void;
  clearSkill: () => void;
  readingAttachments: Ref<boolean>;
  isCoreReady: () => boolean;
  isVoiceReplies: () => boolean;
  isMainWindowFocused: () => boolean;
  notify: (title: string, body: string) => void;
  speakResponse: (content: string) => void | Promise<void>;
  stopSpeaking: () => void;
  stopSpeechRecognition: () => void;
  setActiveNav: (nav: NavKey) => void;
  projectName: (projectId: string) => string | undefined;
  activeProjectId: () => string;
  beforeSend?: () => void;
}

export function useSessions(deps: UseSessionsDeps) {
  const session = ref<Session | null>(null);
  const sessions = ref<Session[]>([]);
  const selectingSessions = ref(false);
  const selectedSessionIds = ref<Set<string>>(new Set());
  const projectSessions = ref<Session[]>([]);
  const selectedProjectId = ref("");
  const messages = ref<Message[]>([]);
  const actions = ref<SessionAction[]>([]);
  let actionsRequest = 0;
  async function loadActions(sessionId: string) {
    const requestId = ++actionsRequest;
    const result = await request<SessionAction[]>(`/v1/sessions/${sessionId}/actions`);
    if (session.value?.id === sessionId && requestId === actionsRequest) actions.value = result;
  }
  const mode = ref<ChatMode>("auto");
  const streaming = ref("");
  const thinking = ref(false);
  const activeAgent = ref<string | null>(null);
  const thinkingStep = ref<MessageKey>("chat.thinking");
  const thinkingLabel = computed(() => t(thinkingStep.value));
  const agentTerminals = ref<Record<string, Array<{ id: string; title: string }>>>({});
  const sessionTerminals = computed(() => (session.value ? agentTerminals.value[session.value.id] ?? [] : []));

  const finishedAgents = ref<Record<string, Array<{ terminalId: string; title: string; reason: string }>>>({});
  const sessionFinishedAgents = computed(() => (session.value ? finishedAgents.value[session.value.id] ?? [] : []));

  function dismissFinishedAgent(terminalId: string) {
    const sessionId = session.value?.id;
    if (!sessionId) return;
    finishedAgents.value = { ...finishedAgents.value, [sessionId]: (finishedAgents.value[sessionId] ?? []).filter((item) => item.terminalId !== terminalId) };
  }

  function summarizeFinishedAgent(item: { terminalId: string; title: string }) {
    dismissFinishedAgent(item.terminalId);
    draft.value = t("wire.readTerminal", { id: item.terminalId, title: item.title });
    void send();
  }

  function dismissAgentTerminal(terminalId: string) {
    const sessionId = session.value?.id;
    if (!sessionId) return;
    agentTerminals.value = { ...agentTerminals.value, [sessionId]: (agentTerminals.value[sessionId] ?? []).filter((item) => item.id !== terminalId) };
  }

  const { connect: connectEvents, disconnect: disconnectEvents, connected, on: onCoreEvent } = useCoreEvents();

  let messagesRequest = 0;
  async function loadMessages(sessionId: string) {
    const requestId = ++messagesRequest;
    const loaded = await request<Message[]>(`/v1/sessions/${sessionId}/messages`);
    if (session.value?.id === sessionId && requestId === messagesRequest) messages.value = loaded;
  }

  async function loadGeneralSessions() {
    sessions.value = await request<Session[]>("/v1/sessions?scope=general");
  }

  async function loadProjectSessions(projectId: string) {
    projectSessions.value = projectId ? await request<Session[]>(`/v1/sessions?projectId=${encodeURIComponent(projectId)}`) : [];
  }

  async function refreshSessionLists() {
    await loadGeneralSessions();
    if (deps.activeProjectId()) await loadProjectSessions(deps.activeProjectId());
  }

  function toggleSessionSelection() {
    selectingSessions.value = !selectingSessions.value;
    if (!selectingSessions.value) selectedSessionIds.value = new Set();
  }

  function toggleSessionChecked(id: string) {
    const next = new Set(selectedSessionIds.value);
    if (next.has(id)) next.delete(id); else next.add(id);
    selectedSessionIds.value = next;
  }

  function toggleSelectAllSessions() {
    selectedSessionIds.value = selectedSessionIds.value.size === sessions.value.length ? new Set() : new Set(sessions.value.map((item) => item.id));
  }

  function newConversation(projectId?: string) {
    disconnectEvents();
    connected.value = false;
    session.value = null;
    messages.value = [];
    actions.value = [];
    streaming.value = "";
    thinking.value = false;
    activeAgent.value = null;
    draft.value = "";
    deps.pendingAttachments.value = [];
    deps.clearChatImageAttachments();
    deps.showPlusMenu.value = false;
    selectedProjectId.value = projectId ?? "";
    deps.setActiveNav("chats");
    activity.value = [projectId ? t("chat.draftInProject", { project: deps.projectName(projectId) ?? t("projects.projectLower") }) : t("chat.draftReady")];
  }

  async function createSession(projectId?: string) {
    disconnectEvents();
    connected.value = false;
    messages.value = [];
    actions.value = [];
    streaming.value = "";
    thinking.value = false;
    activeAgent.value = null;
    const created = await request<Session>("/v1/sessions", { method: "POST", body: JSON.stringify({ title: untitledChat, channel: "desktop", ...(projectId ? { projectId } : {}) }) });
    session.value = created;
    selectedProjectId.value = projectId ?? "";
    connectEvents();
  }

  async function openSession(item: Session) {
    disconnectEvents();
    session.value = item;
    selectedProjectId.value = item.projectId ?? "";
    streaming.value = "";
    thinking.value = false;
    activeAgent.value = null;
    activity.value = [t("chat.continuing", { title: chatTitle(item.title) })];
    try {
      await Promise.all([loadMessages(item.id), loadActions(item.id)]);
      connectEvents();
      deps.setActiveNav("chats");
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("chat.loadFailed"));
    }
  }

  async function deleteSession(item: Session) {
    if (!(await confirmDialog({ title: t("chat.deleteChat"), message: t("chat.deleteMessage", { title: chatTitle(item.title) }), confirmLabel: t("common.delete"), danger: true }))) return;
    try {
      await request<void>(`/v1/sessions/${item.id}`, { method: "DELETE" });
      if (session.value?.id === item.id) newConversation();
      await refreshSessionLists();
      activity.value.push(t("chat.deleted"));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("chat.deleteFailed"));
    }
  }

  async function deleteSelectedSessions() {
    const ids = [...selectedSessionIds.value];
    if (!ids.length) return;
    if (!(await confirmDialog({ title: t("chat.deleteManyTitle"), message: ids.length === 1 ? t("chat.deleteOne") : t("chat.deleteMany", { count: ids.length }), confirmLabel: t("common.delete"), danger: true }))) return;
    try {
      for (const id of ids) await request<void>(`/v1/sessions/${id}`, { method: "DELETE" });
      if (session.value && ids.includes(session.value.id)) newConversation();
      selectedSessionIds.value = new Set();
      selectingSessions.value = false;
      await loadGeneralSessions();
      activity.value.push(ids.length === 1 ? t("chat.deletedOne") : t("chat.deletedMany", { count: ids.length }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("chat.deleteManyFailed"));
    }
  }

  async function send() {
    if (!deps.isCoreReady() || deps.readingAttachments.value || (!draft.value.trim() && !deps.pendingAttachments.value.length && !deps.pendingImageAttachments.value.length)) return;
    deps.beforeSend?.();
    const draftBeforeSend = draft.value.trim();
    const content = deps.buildMessageContent();
    if (content.length > 20_000) { activity.value.push(t("chat.tooLong")); return; }
    let images: Array<{ mimeType: string; fileName: string; data: string }> = [];
    try {
      images = await Promise.all(deps.pendingImageAttachments.value.map(async (attachment) => ({ mimeType: attachment.mimeType, fileName: attachment.name, data: await fileToDataUrl(attachment.file) })));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("chat.imageFailed"));
      return;
    }
    draft.value = "";
    activeAgent.value = null;
    const attachmentCount = deps.pendingAttachments.value.length + images.length;
    activity.value.push(attachmentCount ? t("chat.sentWithFiles", { count: attachmentCount }) : t("chat.sent"));
    try {
      if (!session.value) await createSession(selectedProjectId.value || undefined);
      const currentSession = session.value;
      if (!currentSession) throw new Error(t("chat.prepareFailed"));
      thinking.value = !(["openai", "gemini"].includes(deps.selectedProviderId.value)
        && ["image", "video", "voice"].includes(modelPurpose(deps.selectedModel.value).kind));
      thinkingStep.value = "chat.thinking";
      await request(`/v1/conversations/${currentSession.id}/messages`, { method: "POST", body: JSON.stringify({ content, mode: mode.value, voice: deps.isVoiceReplies(), ...(deps.selectedProviderId.value ? { providerId: deps.selectedProviderId.value } : {}), ...(deps.selectedModel.value ? { model: deps.selectedModel.value } : {}), ...(images.length ? { images } : {}) }) });
      await loadMessages(currentSession.id).catch(() => { activity.value.push(t("chat.receivedReload")); });
      if (!currentSession.summary) session.value = { ...currentSession, summary: content.slice(0, 160) };
      deps.pendingAttachments.value = [];
      deps.clearChatImageAttachments();
      deps.clearSkill();
      deps.showPlusMenu.value = false;
    } catch (error: unknown) {
      thinking.value = false;
      if (!draft.value) draft.value = draftBeforeSend;
      activity.value.push(error instanceof Error ? error.message : t("chat.sendFailed"));
      return;
    }
    try { await refreshSessionLists(); }
    catch (error: unknown) { activity.value.push(error instanceof Error ? error.message : t("chat.sentHistoryFailed")); }
  }

  async function cancel() {
    if (!session.value) return;
    try { await request(`/v1/conversations/${session.value.id}/cancel`, { method: "POST" }); } catch { /* a geração pode já ter terminado */ }
    activity.value.push(t("chat.stopped"));
    streaming.value = "";
    thinking.value = false;
    deps.stopSpeechRecognition();
    deps.stopSpeaking();
  }

  async function changeProjectContext() {
    if (selectedProjectId.value === (session.value?.projectId ?? "")) return;
    if (!session.value) return;
    newConversation(selectedProjectId.value || undefined);
  }

  function onProjectContextChange(event: Event) {
    selectedProjectId.value = (event.target as HTMLSelectElement).value;
    void changeProjectContext();
  }

  onCoreEvent((event) => {
    if (event.type === "session.title.updated") {
      const title = String(event.payload.title ?? "").trim();
      if (title && event.sessionId) {
        if (session.value?.id === event.sessionId) session.value = { ...session.value, title };
        sessions.value = sessions.value.map((item) => item.id === event.sessionId ? { ...item, title } : item);
        projectSessions.value = projectSessions.value.map((item) => item.id === event.sessionId ? { ...item, title } : item);
        void refreshSessionLists();
      }
    }
    if (event.sessionId !== session.value?.id) return;
    if (event.type === "assistant.agent_active") {
      activeAgent.value = String(event.payload.agent ?? "") || null;
    }
    if (event.type === "tool.started") {
      const toolName = String(event.payload.tool ?? "tool");
      thinking.value = toolName !== "media.generate";
      thinkingStep.value = toolName === "web.search" ? "chat.searchingWeb" : toolName.startsWith("git.") ? "chat.checkingProject" : "chat.checkingInfo";
      activity.value.push(t("chat.toolStarting", { tool: toolName }));
      void loadActions(event.sessionId!).catch(() => {});
    }
    if (event.type === "terminal.agent_finished" && session.value) {
      const terminalId = String(event.payload.terminalId ?? "");
      const title = String(event.payload.title ?? t("common.agent"));
      const reason = String(event.payload.reason ?? "idle");
      const current = (finishedAgents.value[session.value.id] ?? []).filter((item) => item.terminalId !== terminalId);
      finishedAgents.value = { ...finishedAgents.value, [session.value.id]: [...current, { terminalId, title, reason }] };
      if (!deps.isMainWindowFocused()) deps.notify(t("chat.agentFinished"), `${title} ${reason === "exited" ? t("chat.agentExited") : t("chat.agentIdle")}`);
    }
    if (event.type === "tool.completed" && (event.payload.tool === "agent.open_project" || event.payload.tool === "agent.delegate")) {
      const data = event.payload.data as { terminalId?: unknown; agent?: unknown; projectName?: unknown; project?: unknown } | undefined;
      if (typeof data?.terminalId === "string" && session.value) {
        const title = `${String(data.agent ?? t("chat.agentLower"))} · ${String(data.projectName ?? data.project ?? t("projects.projectLower"))}`;
        agentTerminals.value = { ...agentTerminals.value, [session.value.id]: [...(agentTerminals.value[session.value.id] ?? []), { id: data.terminalId, title }] };
      }
    }
    if (["tool.completed", "tool.failed"].includes(event.type) && event.payload.tool === "media.generate") thinking.value = false;
    if (event.type === "tool.completed") {
      thinkingStep.value = "chat.thinking";
      activity.value.push(t("chat.toolDone", { tool: String(event.payload.tool ?? "Tool"), summary: String(event.payload.summary ?? "ok") }));
      void loadActions(event.sessionId!).catch(() => {});
    }
    if (event.type === "tool.failed") {
      activity.value.push(t("chat.toolFailed", { tool: String(event.payload.tool ?? "Tool"), summary: String(event.payload.summary ?? event.payload.code ?? t("chat.error")) }));
      void loadActions(event.sessionId!).catch(() => {});
    }
    if (event.type === "assistant.token") { thinking.value = false; streaming.value += String(event.payload.token ?? ""); }
    if (event.type === "assistant.message.completed" && session.value) {
      const answer = String(event.payload.content ?? streaming.value);
      void loadMessages(session.value.id).catch(() => { activity.value.push(t("chat.answeredReload")); });
      streaming.value = "";
      thinking.value = false;
      activeAgent.value = null;
      activity.value.push(t("chat.answeredVia", { provider: String(event.payload.provider ?? "LLM") }));
      if (deps.isVoiceReplies()) void deps.speakResponse(answer);
      if (!deps.isMainWindowFocused()) deps.notify(t("chat.answered"), answer.slice(0, 160));
      void refreshSessionLists();
    }
    if (event.type === "assistant.message.failed") {
      const errorMsg = String(event.payload.message ?? t("chat.providerUnavailable"));
      if (session.value) {
        messages.value.push({
          id: crypto.randomUUID(),
          sessionId: session.value.id,
          role: "assistant",
          content: t("chat.answerFailed", { error: errorMsg }),
          provider: null,
          model: null,
          createdAt: event.timestamp
        });
      }
      activity.value.push(errorMsg);
      streaming.value = "";
      thinking.value = false;
      activeAgent.value = null;
    }
  });

  return {
    session,
    sessions,
    selectingSessions,
    selectedSessionIds,
    projectSessions,
    selectedProjectId,
    messages,
    actions,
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
    createSession,
    openSession,
    refreshSessionLists,
    newConversation,
    send,
    cancel,
    changeProjectContext,
    onProjectContextChange,
    loadGeneralSessions,
    toggleSessionSelection,
    toggleSessionChecked,
    toggleSelectAllSessions,
    deleteSession,
    deleteSelectedSessions,
    loadProjectSessions
  };
}
