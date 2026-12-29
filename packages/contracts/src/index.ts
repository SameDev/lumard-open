import { z } from "zod";

export const channelSchema = z.enum(["desktop", "voice", "cli", "telegram", "system"]);
export type Channel = z.infer<typeof channelSchema>;

export const sessionSchema = z.object({
  id: z.string(),
  title: z.string(),
  channel: channelSchema,
  projectId: z.string().nullable(),
  status: z.enum(["active", "completed", "cancelled"]),
  startedAt: z.string(),
  endedAt: z.string().nullable(),
  summary: z.string().nullable()
});
export type Session = z.infer<typeof sessionSchema>;

export const imageAttachmentSchema = z.object({
  mimeType: z.string().trim().regex(/^image\//i).max(120),
  fileName: z.string().trim().min(1).max(255),
  data: z.string().trim().min(1).max(12_000_000)
});
export type ImageAttachment = z.infer<typeof imageAttachmentSchema>;

export const messageSchema = z.object({
  id: z.string(),
  sessionId: z.string(),
  role: z.enum(["user", "assistant", "system"]),
  content: z.string(),
  provider: z.string().nullable(),
  model: z.string().nullable(),
  agent: z.enum(["prisma"]).nullable().optional(),
  modelDurationMs: z.number().int().nonnegative().nullable().optional(),
  turnDurationMs: z.number().int().nonnegative().nullable().optional(),
  feedback: z.enum(["useful", "incorrect"]).nullable().optional(),
  attachments: z.array(imageAttachmentSchema).optional(),
  createdAt: z.string()
});
export type Message = z.infer<typeof messageSchema>;

export const createSessionInputSchema = z.object({
  title: z.string().trim().min(1).max(200).default("Nova conversa"),
  channel: channelSchema.default("desktop"),
  projectId: z.string().trim().min(1).optional()
});

export const sendMessageInputSchema = z.object({
  content: z.string().trim().min(1).max(20_000),
  mode: z.enum(["auto", "private", "fast", "think"]).default("auto"),
  providerId: z.string().trim().min(1).max(80).optional(),
  model: z.string().trim().min(1).max(200).optional(),
  images: z.array(imageAttachmentSchema).max(2).default([]),
  // True when this turn's reply will be read aloud (Livechat) — lets the
  // Core adapt the system prompt for TTS instead of the model guessing.
  voice: z.boolean().default(false)
});
export type SendMessageInput = z.infer<typeof sendMessageInputSchema>;

export const llmProviderUsageSchema = z.object({
  requestsLimit: z.number().nonnegative().optional(),
  requestsRemaining: z.number().nonnegative().optional(),
  tokensLimit: z.number().nonnegative().optional(),
  tokensRemaining: z.number().nonnegative().optional(),
  capturedAt: z.string()
});
export type LlmProviderUsage = z.infer<typeof llmProviderUsageSchema>;

export const llmProviderSchema = z.object({
  id: z.string(),
  label: z.string(),
  kind: z.enum(["ollama", "openai", "anthropic", "gemini"]),
  configured: z.boolean(),
  models: z.array(z.string()),
  baseUrl: z.string().nullable(),
  usage: llmProviderUsageSchema.optional()
});
export type LlmProvider = z.infer<typeof llmProviderSchema>;

export const llmPreferenceSchema = z.object({
  providerId: z.string().nullable(),
  model: z.string().nullable()
});
export type LlmPreference = z.infer<typeof llmPreferenceSchema>;

export const updateLlmPreferenceInputSchema = z.object({
  providerId: z.string().trim().min(1).max(80),
  model: z.string().trim().min(1).max(200)
});

export const eventSchema = z.object({
  eventId: z.string(),
  timestamp: z.string(),
  type: z.enum([
    "assistant.token",
    "assistant.sentence",
    "assistant.agent_active",
    "assistant.message.completed",
    "assistant.message.failed",
    "session.created",
    "session.title.updated",
    "tool.started",
    "media.generation.updated",
    "tool.completed",
    "tool.failed",
    "file.undone",
    "terminal.opened",
    "terminal.agent_finished",
    "terminal.agent_needs_input",
    "terminal.recovered",
    "agent_run.reviewed",
    "agent_run.checks_finished",
    "project.changed",
    "project.file_changed",
    "project.commit_created",
    "system.notification",
    "notification.feedback_recorded",
    "focus.updated",
    "voice.state",
    "voice.level",
    "voice.panel",
    "voice.command",
    "settings.updated",
    "ollama.pull.progress",
    "ollama.pull.completed",
    "ollama.pull.failed",
    "ollama.model.deleted"
  ]),
  sessionId: z.string().optional(),
  payload: z.record(z.unknown())
});
export type LumardEvent = z.infer<typeof eventSchema>;

export const fileChangeSchema = z.object({ id: z.string(), path: z.string(), tool: z.string(), createdAt: z.string(), created: z.boolean() });
export type FileChange = z.infer<typeof fileChangeSchema>;

export const pullOllamaModelInputSchema = z.object({ name: z.string().trim().min(1).max(160) });
export type PullOllamaModelInput = z.infer<typeof pullOllamaModelInputSchema>;

export const terminalKindSchema = z.enum(["shell", "claude", "codex", "opencode", "agy"]);
export const terminalDescriptorSchema = z.object({ id: z.string(), kind: terminalKindSchema, title: z.string(), projectId: z.string().nullable(), cwd: z.string(), running: z.boolean() });
export type TerminalDescriptor = z.infer<typeof terminalDescriptorSchema>;
export const createTerminalInputSchema = z.object({ kind: terminalKindSchema.default("shell"), projectId: z.string().trim().min(1).optional(), repoId: z.string().trim().min(1).optional() });
export const terminalControlMessageSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("input"), data: z.string().max(16_000) }),
  z.object({ type: z.literal("resize"), cols: z.number().int().min(20).max(300), rows: z.number().int().min(5).max(120) }),
  z.object({ type: z.literal("close") })
]);

export const healthResponseSchema = z.object({
  status: z.literal("ok"),
  service: z.literal("lumard-core"),
  version: z.string(),
  database: z.literal("ok")
});

export const projectSchema = z.object({
  id: z.string(),
  slug: z.string(),
  name: z.string(),
  path: z.string(),
  repositoryUrl: z.string().nullable(),
  defaultBranch: z.string().nullable(),
  preferredAgent: z.string().nullable(),
  obsidianNotePath: z.string().nullable(),
  settingsJson: z.string().nullable(),
  groupPath: z.string().nullable(),
  createdAt: z.string(),
  updatedAt: z.string()
});
export type Project = z.infer<typeof projectSchema>;

export const projectRepoSchema = z.object({
  id: z.string(),
  projectId: z.string(),
  name: z.string(),
  path: z.string(),
  repositoryUrl: z.string().nullable(),
  defaultBranch: z.string().nullable(),
  preferredAgent: z.string().nullable(),
  position: z.number().int().nonnegative(),
  createdAt: z.string(),
  updatedAt: z.string()
});
export type ProjectRepo = z.infer<typeof projectRepoSchema>;

export const discoveredRepoSchema = z.object({
  name: z.string(),
  path: z.string(),
  repositoryUrl: z.string().nullable(),
  defaultBranch: z.string().nullable(),
  alreadyRegistered: z.boolean()
});
export type DiscoveredRepo = z.infer<typeof discoveredRepoSchema>;

export const createProjectRepoInputSchema = z.object({
  name: z.string().trim().min(1).max(80),
  path: z.string().trim().min(1).max(1_000),
  repositoryUrl: z.string().trim().max(500).optional(),
  defaultBranch: z.string().trim().max(120).optional(),
  preferredAgent: z.enum(["claude", "codex"]).optional()
});
export type CreateProjectRepoInput = z.infer<typeof createProjectRepoInputSchema>;

export const updateProjectRepoInputSchema = createProjectRepoInputSchema.omit({ path: true }).partial();
export type UpdateProjectRepoInput = z.infer<typeof updateProjectRepoInputSchema>;

export const projectFileSchema = z.object({
  id: z.string(),
  projectId: z.string(),
  fileName: z.string(),
  sizeBytes: z.number().int().nonnegative(),
  mimeType: z.string().nullable(),
  createdAt: z.string()
});
export type ProjectFile = z.infer<typeof projectFileSchema>;

export const taskStatusSchema = z.enum(["open", "completed"]);
export const taskPrioritySchema = z.enum(["low", "normal", "high"]);
export const projectResumeSchema = z.object({
  projectId: z.string(),
  projectName: z.string(),
  lastSession: z.object({ id: z.string(), title: z.string(), summary: z.string().nullable(), updatedAt: z.string() }).nullable(),
  nextStep: z.string().nullable(),
  nextStepSource: z.object({ kind: z.literal("focus_session"), id: z.string(), recordedAt: z.string(), outcome: z.string().nullable() }).nullable(),
  lastDecision: z.object({ id: z.string(), title: z.string(), content: z.string(), updatedAt: z.string(), basis: z.string().nullable(), evidence: z.string().nullable(), sourceSessionId: z.string() }).nullable(),
  openTasks: z.array(z.object({ id: z.string(), title: z.string(), priority: taskPrioritySchema, updatedAt: z.string() })).max(3),
  lastChange: z.object({ id: z.string(), kind: z.enum(["project.file_changed", "project.commit_created"]), at: z.string() }).nullable()
});
export type ProjectResume = z.infer<typeof projectResumeSchema>;
export const taskSourceSchema = z.enum(["lumard", "clickup"]);
export const taskSchema = z.object({
  id: z.string(), title: z.string(), details: z.string().nullable(), status: taskStatusSchema, priority: taskPrioritySchema,
  projectId: z.string().nullable(), source: taskSourceSchema, externalId: z.string().nullable(), createdAt: z.string(), updatedAt: z.string()
});
export type Task = z.infer<typeof taskSchema>;
export const createTaskInputSchema = z.object({
  title: z.string().trim().min(1).max(180), details: z.string().trim().max(4_000).optional(), priority: taskPrioritySchema.default("normal"), projectId: z.string().trim().min(1).optional(),
  source: taskSourceSchema.default("lumard"), externalId: z.string().trim().min(1).max(200).optional()
});
export const updateTaskInputSchema = z.object({ title: z.string().trim().min(1).max(180).optional(), details: z.string().trim().max(4_000).nullable().optional(), status: taskStatusSchema.optional(), priority: taskPrioritySchema.optional() }).strict().refine((value) => Object.keys(value).length > 0);

export const focusStateSchema = z.enum(["focusing", "short_break", "long_break", "paused", "ended", "cancelled", "expired"]);
export type FocusState = z.infer<typeof focusStateSchema>;
export const focusOutcomeSchema = z.enum(["completed", "partial", "blocked", "abandoned"]);
export type FocusOutcome = z.infer<typeof focusOutcomeSchema>;
export const focusPresetSchema = z.enum(["deep", "admin", "study", "custom"]);
export type FocusPreset = z.infer<typeof focusPresetSchema>;
export const focusSessionSchema = z.object({
  id: z.string(), goal: z.string(), projectId: z.string().nullable(), preset: focusPresetSchema,
  focusMinutes: z.number(), shortBreakMinutes: z.number(), longBreakMinutes: z.number(),
  cyclesTotal: z.number(), cycle: z.number(), state: focusStateSchema, resumeState: focusStateSchema.nullable(),
  phaseEndsAt: z.string().nullable(), remainingSecs: z.number().nullable(), deadlineAt: z.string().nullable(), deadlineWarnedAt: z.string().nullable(),
  startedAt: z.string(), endedAt: z.string().nullable(), outcome: focusOutcomeSchema.nullable(), note: z.string().nullable(), nextStep: z.string().nullable(),
  createdAt: z.string(), updatedAt: z.string(), remainingInPhaseSecs: z.number().nullable(), deadlineLocal: z.string().nullable()
});
export type FocusSession = z.infer<typeof focusSessionSchema>;
export const focusCurrentSchema = z.object({ session: focusSessionSchema.nullable(), nextStep: z.string().nullable() });
export type FocusCurrent = z.infer<typeof focusCurrentSchema>;
export const startFocusInputSchema = z.object({
  goal: z.string().trim().min(1).max(240), projectId: z.string().trim().min(1).optional(), preset: focusPresetSchema.default("deep"),
  cycles: z.number().int().min(1).max(8).optional(), focusMinutes: z.number().int().min(1).max(240).optional(),
  shortBreakMinutes: z.number().int().min(1).max(240).optional(), longBreakMinutes: z.number().int().min(1).max(240).optional(),
  deadline: z.string().trim().min(1).optional()
});
export type StartFocusInput = z.infer<typeof startFocusInputSchema>;
export const finishFocusInputSchema = z.object({
  outcome: focusOutcomeSchema.optional(), note: z.string().trim().max(1_000).optional(), nextStep: z.string().trim().max(1_000).optional()
});
export type FinishFocusInput = z.infer<typeof finishFocusInputSchema>;
export const weekdaySchema = z.enum(["seg", "ter", "qua", "qui", "sex", "sab", "dom"]);
export type Weekday = z.infer<typeof weekdaySchema>;
export const routineAlertSchema = z.object({
  id: z.string(), title: z.string(), message: z.string(), timeOfDay: z.string(), weekdays: z.array(weekdaySchema), enabled: z.boolean(),
  skipDate: z.string().nullable(), lastFiredDate: z.string().nullable(), createdAt: z.string(), updatedAt: z.string()
});
export type RoutineAlert = z.infer<typeof routineAlertSchema>;
export const routineAlertInputSchema = z.object({
  title: z.string().trim().min(1).max(80), message: z.string().trim().min(1).max(300),
  timeOfDay: z.string().regex(/^([01]?\d|2[0-3]):[0-5]\d$/), weekdays: z.array(weekdaySchema).min(1), enabled: z.boolean().default(true)
});
export type RoutineAlertInput = z.infer<typeof routineAlertInputSchema>;
export const focusPreferencesSchema = z.object({ notifyStart: z.boolean(), notifyBreaks: z.boolean() });
export type FocusPreferences = z.infer<typeof focusPreferencesSchema>;

export const memoryCategorySchema = z.enum(["identity", "preference", "procedure", "project", "decision", "person", "idea", "pending", "knowledge"]);
export const memoryBasisSchema = z.enum(["explicit", "inferred"]);
export const memorySchema = z.object({
  id: z.string(), category: memoryCategorySchema, title: z.string(), content: z.string(),
  // Provenance: which conversation (if any) was open when this memory was
  // saved — sourceSessionTitle is a read-only join, never set by the client.
  sourceSessionId: z.string().nullable(), sourceSessionTitle: z.string().nullable(),
  // null: written by the user himself (app, "lembra que…"). "explicit"/"inferred":
  // proposed by Lumard from the user's quoted words (evidence) and confirmed by him.
  basis: memoryBasisSchema.nullable().optional(), evidence: z.string().nullable().optional(), sourceMessageId: z.string().nullable().optional(),
  createdAt: z.string(), updatedAt: z.string()
});
export type Memory = z.infer<typeof memorySchema>;
export const adaptiveMemoryScopeSchema = z.enum(["global", "project"]);
export const adaptiveMemoryKindSchema = z.enum(["preference", "context"]);
export const adaptiveMemoryStatusSchema = z.enum(["candidate", "active", "dismissed"]);
// Learned from the user's own messages, never typed by him. Separate from
// `memorySchema` (explicit/confirmed): nothing here is promoted into that
// table. "global" applies in every conversation; "project" only in sessions
// of `projectId`. A candidate becomes active once seen in 2+ conversations.
export const adaptiveMemorySchema = z.object({
  id: z.string(), scope: adaptiveMemoryScopeSchema, projectId: z.string().nullable(), kind: adaptiveMemoryKindSchema,
  content: z.string(), status: adaptiveMemoryStatusSchema, sessionCount: z.number().int().nonnegative(),
  sources: z.array(z.object({ messageId: z.string(), sessionId: z.string(), evidence: z.string(), createdAt: z.string() })),
  createdAt: z.string(), updatedAt: z.string(), lastSeenAt: z.string()
});
export type AdaptiveMemory = z.infer<typeof adaptiveMemorySchema>;
export const adaptiveMemoryExportSchema = z.object({ version: z.literal(1), exportedAt: z.string(), memories: z.array(adaptiveMemorySchema) });
export type AdaptiveMemoryExport = z.infer<typeof adaptiveMemoryExportSchema>;
export const createMemoryInputSchema = z.object({
  category: memoryCategorySchema, title: z.string().trim().min(1).max(120), content: z.string().trim().min(1).max(10_000),
  sourceSessionId: z.string().trim().min(1).optional()
});
export const updateMemoryInputSchema = z.object({ category: memoryCategorySchema.optional(), title: z.string().trim().min(1).max(120).optional(), content: z.string().trim().min(1).max(10_000).optional() }).strict().refine((value) => Object.keys(value).length > 0);

const dailyAtSchema = z.string().regex(/^([01]\d|2[0-3]):[0-5]\d$/, "dailyAt deve estar no formato HH:MM (24h)");

// A deliberately narrow subset of eventSchema's `type` — just the kinds that
// are rare/meaningful enough to be a sane routine trigger. "assistant.token"
// and the other high-frequency/self-referential kinds are left out on
// purpose: wiring a routine to those would fire it on every streamed token.
export const routineEventTriggerSchema = z.enum([
  "tool.failed",
  "system.notification",
  "project.changed",
  "project.file_changed",
  "project.commit_created",
  "terminal.opened",
  "ollama.pull.failed",
  "ollama.model.deleted"
]);
export type RoutineEventTrigger = z.infer<typeof routineEventTriggerSchema>;

export const routineSchema = z.object({
  id: z.string(), name: z.string(), prompt: z.string(),
  enabled: z.boolean(), dailyAt: z.string().nullable(), eventTrigger: routineEventTriggerSchema.nullable(), lastRunAt: z.string().nullable(),
  createdAt: z.string(), updatedAt: z.string()
});
export type Routine = z.infer<typeof routineSchema>;
export const createRoutineInputSchema = z.object({ name: z.string().trim().min(1).max(100), prompt: z.string().trim().min(1).max(8_000), dailyAt: dailyAtSchema.optional(), eventTrigger: routineEventTriggerSchema.optional() });
export const updateRoutineInputSchema = z.object({ enabled: z.boolean().optional(), dailyAt: dailyAtSchema.nullable().optional(), eventTrigger: routineEventTriggerSchema.nullable().optional() });

export const uiThemeSchema = z.enum(["system", "light", "dark"]);
export type UiTheme = z.infer<typeof uiThemeSchema>;
export const uiLanguageSchema = z.enum(["en", "pt-BR"]);
export type UiLanguage = z.infer<typeof uiLanguageSchema>;
export const uiPreferencesSchema = z.object({ defaultMode: z.enum(["auto", "private", "fast", "think"]), voiceReplies: z.boolean(), localControl: z.boolean().default(false), systemNotifications: z.boolean().default(false), theme: uiThemeSchema.default("system"), language: uiLanguageSchema.default("pt-BR") });
export type UiPreferences = z.infer<typeof uiPreferencesSchema>;
export const updateUiPreferencesInputSchema = uiPreferencesSchema;

export const voiceSpeakInputSchema = z.object({ text: z.string().trim().min(1).max(4_000) });
export type VoiceSpeakInput = z.infer<typeof voiceSpeakInputSchema>;
export const voiceTurnInputSchema = z.object({ text: z.string().trim().min(1).max(4_000) });
export type VoiceTurnInput = z.infer<typeof voiceTurnInputSchema>;
export const voiceTurnResultSchema = z.object({
  sessionId: z.string(),
  reply: z.string(),
  confirmations: z.array(z.object({ id: z.string().nullable(), toolName: z.string().nullable(), message: z.string().nullable() })),
  completed: z.boolean()
});
export type VoiceTurnResult = z.infer<typeof voiceTurnResultSchema>;
export const voiceStateSchema = z.enum(["idle", "listening", "thinking", "speaking", "muted"]);
export type VoiceState = z.infer<typeof voiceStateSchema>;
export const voiceStateInputSchema = z.object({ state: voiceStateSchema, caption: z.string().trim().min(1).max(280).optional() });
export const voicePanelSchema = z.object({
  title: z.string().trim().min(1).max(80),
  items: z.array(z.object({ label: z.string().trim().min(1).max(60), value: z.string().trim().min(1).max(200) })).min(1).max(8)
});
export type VoicePanel = z.infer<typeof voicePanelSchema>;
export const voiceCommandSchema = z.enum(["mute", "unmute", "listen"]);
export const voiceCommandInputSchema = z.object({ command: voiceCommandSchema });
export type VoiceCommand = z.infer<typeof voiceCommandSchema>;

export const mediaActionSchema = z.enum(["pause", "resume", "next", "previous"]);
export type MediaAction = z.infer<typeof mediaActionSchema>;
export const mediaDuckInputSchema = z.object({ active: z.boolean() });

export const todaySummarySchema = z.object({
  confirmations: z.array(z.object({ id: z.string(), toolName: z.string(), description: z.string(), risk: z.string(), expiresAt: z.string(), status: z.string() }).passthrough()),
  alerts: z.array(z.object({ id: z.string(), title: z.string().nullable(), body: z.string().nullable(), at: z.string(), feedback: z.enum(["useful", "later", "irrelevant"]).nullable() })),
  turns: z.array(z.object({ id: z.string(), text: z.string(), at: z.string(), channel: z.string(), project: z.string().nullable() })).default([]),
  reminders: z.array(z.object({ id: z.string(), text: z.string(), dueAt: z.string() })).default([]),
  decisions: z.array(z.object({ description: z.string(), outcome: z.enum(["GO", "NO-GO"]), at: z.string().nullable() })).default([]),
  nowPlaying: z.object({ title: z.string(), artist: z.string(), playing: z.boolean() }).nullable()
});
export type TodaySummary = z.infer<typeof todaySummarySchema>;

export const activityResponseSchema = z.object({
  entries: z.array(z.object({ id: z.string(), kind: z.enum(["event", "tool"]), title: z.string(), detail: z.string().nullable(), status: z.string(), createdAt: z.string() }))
});
export type ActivityResponse = z.infer<typeof activityResponseSchema>;

// Aggregated over tool calls, confirmations, usage and explicit message feedback.
export const activityStatsSchema = z.object({
  rangeDays: z.number().int().positive(),
  totalCalls: z.number().int().nonnegative(),
  completed: z.number().int().nonnegative(),
  failed: z.number().int().nonnegative(),
  byRisk: z.array(z.object({ risk: z.string(), count: z.number().int().nonnegative() })),
  byTool: z.array(z.object({ toolName: z.string(), count: z.number().int().nonnegative(), failed: z.number().int().nonnegative() })),
  recentFailures: z.array(z.object({ id: z.string(), toolName: z.string(), summary: z.string().nullable(), startedAt: z.string() })),
  pendingConfirmations: z.number().int().nonnegative(),
  byRequestType: z.array(z.object({
    requestType: z.string(), channel: z.string(), requestedMode: z.string(), resolvedMode: z.string(),
    provider: z.string(), model: z.string(), replies: z.number().int().nonnegative(),
    timedReplies: z.number().int().nonnegative(), avgTurnMs: z.number().nonnegative().nullable(),
    useful: z.number().int().nonnegative(), incorrect: z.number().int().nonnegative()
  })).default([]),
  recentTraces: z.array(z.object({
    turnId: z.string(), sessionId: z.string(), startedAt: z.string(),
    provider: z.string().nullable(), model: z.string().nullable(),
    requestType: z.string().nullable(), channel: z.string().nullable(),
    requestedMode: z.string().nullable(), resolvedMode: z.string().nullable(),
    turnDurationMs: z.number().int().nonnegative().nullable(), feedback: z.string().nullable(),
    tools: z.array(z.object({ name: z.string(), status: z.string(), startedAt: z.string(), durationMs: z.number().int().nonnegative().nullable() }))
  })).default([]),
  byModel: z.array(z.object({
    provider: z.string().nullable(), model: z.string().nullable(), replies: z.number().int().nonnegative(),
    llmCalls: z.number().int().nonnegative(), promptTokens: z.number().int().nonnegative(),
    completionTokens: z.number().int().nonnegative(), durationMs: z.number().int().nonnegative(),
    cachedPromptTokens: z.number().int().nonnegative(), avgToolsOffered: z.number().nonnegative(),
    useful: z.number().int().nonnegative(), incorrect: z.number().int().nonnegative()
  }))
});
export type ActivityStats = z.infer<typeof activityStatsSchema>;

export const integrationStatusSchema = z.object({ id: z.string(), label: z.string(), configured: z.boolean(), env: z.array(z.string()) });
export const integrationsStatusResponseSchema = z.object({ envFileError: z.string().nullable(), integrations: z.array(integrationStatusSchema) });
export type IntegrationsStatusResponse = z.infer<typeof integrationsStatusResponseSchema>;

export const settingsResponseSchema = z.object({ preferences: uiPreferencesSchema, internetSearchConfigured: z.boolean(), envFileError: z.string().nullable().optional() });
export type SettingsResponse = z.infer<typeof settingsResponseSchema>;

export const uploadProjectFileInputSchema = z.object({
  fileName: z.string().trim().min(1).max(255),
  content: z.string().max(2_000_000),
  mimeType: z.string().trim().max(120).optional()
});
export type UploadProjectFileInput = z.infer<typeof uploadProjectFileInputSchema>;

export const registerProjectInputSchema = z.object({
  slug: z.string().trim().regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/, "slug inválido"),
  name: z.string().trim().min(1).max(120),
  path: z.string().trim().min(1).max(1_000),
  // A GitHub URL (https://github.com/owner/repo, git@github.com:owner/repo.git,
  // or a bare owner/repo) — lets github.* tools resolve which repo a project means.
  repositoryUrl: z.string().trim().min(1).max(500).optional(),
  defaultBranch: z.string().trim().min(1).max(200).optional(),
  preferredAgent: z.enum(["claude", "codex"]).optional(),
  obsidianNotePath: z.string().trim().min(1).max(500).optional(),
  groupPath: z.string().trim().max(200).optional()
});
export type RegisterProjectInput = z.infer<typeof registerProjectInputSchema>;

export const executeToolInputSchema = z.object({
  sessionId: z.string().trim().min(1).optional(),
  input: z.unknown().default({})
});

export const toolRiskSchema = z.enum(["read", "write", "dangerous"]);
export type ToolRisk = z.infer<typeof toolRiskSchema>;

export const toolDescriptorSchema = z.object({ name: z.string(), description: z.string(), risk: toolRiskSchema, timeoutMs: z.number().int().positive(), requiresLocalControl: z.boolean().optional() });
export type ToolDescriptor = z.infer<typeof toolDescriptorSchema>;

export const confirmationStatusSchema = z.enum(["pending", "confirmed", "rejected", "expired"]);
export type ConfirmationStatus = z.infer<typeof confirmationStatusSchema>;
export const confirmationSchema = z.object({
  id: z.string(), toolName: z.string(), description: z.string(), risk: toolRiskSchema, channel: channelSchema,
  expiresAt: z.string(), confirmedAt: z.string().nullable(), rejectedAt: z.string().nullable(), confirmedBy: z.string().nullable(),
  status: confirmationStatusSchema
});
export type Confirmation = z.infer<typeof confirmationSchema>;
export const requestConfirmationInputSchema = z.object({
  description: z.string().trim().min(1).max(400),
  input: z.unknown().default({}),
  sessionId: z.string().trim().min(1).optional()
});
export type RequestConfirmationInput = z.infer<typeof requestConfirmationInputSchema>;

export const sitrepSystemSchema = z.object({
  uptimeSeconds: z.number().nonnegative(),
  memory: z.object({
    freeBytes: z.number().nonnegative(),
    totalBytes: z.number().nonnegative()
  }),
  cpuLoad: z
    .object({
      load1m: z.number(),
      load5m: z.number(),
      load15m: z.number()
    })
    .nullable()
});
export type SitrepSystem = z.infer<typeof sitrepSystemSchema>;

export const sitrepResponseSchema = z.object({
  spoken: z.string(),
  dirtyProjects: z.array(z.string()),
  dockerContainers: z.array(z.string()),
  openTasksCount: z.number().int().nonnegative(),
  pendingConfirmationsCount: z.number().int().nonnegative(),
  remindersCount: z.number().int().nonnegative(),
  system: sitrepSystemSchema
});
export type SitrepResponse = z.infer<typeof sitrepResponseSchema>;

export const infraContainerStateSchema = z.enum(["running", "stopped", "paused", "restarting", "unknown"]);
export const infraContainerSchema = z.object({
  id: z.string(),
  name: z.string(),
  image: z.string(),
  state: infraContainerStateSchema,
  status: z.string(),
  cpuPercent: z.number().nullable(),
  memoryBytes: z.number().nonnegative().nullable(),
  ports: z.array(z.string()),
  controllable: z.boolean()
});
export type InfraContainer = z.infer<typeof infraContainerSchema>;

export const infraHostSchema = z.object({
  cpuPercent: z.number().nullable(),
  temperatureCelsius: z.number().nullable(),
  memoryUsedBytes: z.number().nonnegative(),
  memoryTotalBytes: z.number().nonnegative(),
  diskUsedBytes: z.number().nonnegative().nullable(),
  diskTotalBytes: z.number().nonnegative().nullable(),
  netRxBytes: z.number().nonnegative().nullable(),
  netTxBytes: z.number().nonnegative().nullable(),
  uptimeSeconds: z.number().nonnegative().nullable()
});
export type InfraHost = z.infer<typeof infraHostSchema>;

export const infraSourceSchema = z.object({
  id: z.string(),
  label: z.string(),
  online: z.boolean(),
  error: z.string().nullable(),
  host: infraHostSchema.nullable(),
  containers: z.array(infraContainerSchema)
});
export type InfraSource = z.infer<typeof infraSourceSchema>;

export const infraSnapshotSchema = z.object({
  sources: z.array(infraSourceSchema),
  generatedAt: z.string()
});
export type InfraSnapshot = z.infer<typeof infraSnapshotSchema>;

export const infraContainerActionSchema = z.enum(["start", "stop", "restart"]);
export type InfraContainerAction = z.infer<typeof infraContainerActionSchema>;

export const hostProcessSchema = z.object({
  pid: z.number().int(),
  name: z.string(),
  cpuPercent: z.string(),
  memoryPercent: z.string(),
  elapsedSeconds: z.number(),
  command: z.string()
});
export type HostProcess = z.infer<typeof hostProcessSchema>;
export const hostProcessesResponseSchema = z.object({ processes: z.array(hostProcessSchema), total: z.number() });

export const containerProcessSchema = z.object({
  pid: z.string(),
  user: z.string(),
  cpuPercent: z.string(),
  memoryPercent: z.string(),
  elapsed: z.string(),
  command: z.string()
});
export type ContainerProcess = z.infer<typeof containerProcessSchema>;
export const containerProcessesResponseSchema = z.object({ processes: z.array(containerProcessSchema) });

export const chatQuestionSchema = z.object({
  header: z.string().max(24).optional(),
  question: z.string().min(1).max(400),
  options: z.array(z.object({ label: z.string().min(1).max(80), description: z.string().max(240).optional() })).min(2).max(6),
  multiSelect: z.boolean().default(false)
});
export type ChatQuestion = z.infer<typeof chatQuestionSchema>;
export const chatQuestionBlockSchema = z.object({ questions: z.array(chatQuestionSchema).min(1).max(4) });

export const skillSummarySchema = z.object({
  name: z.string(),
  description: z.string(),
  trusted: z.boolean()
});
export type SkillSummary = z.infer<typeof skillSummarySchema>;
export const skillsResponseSchema = z.object({ skills: z.array(skillSummarySchema) });

export const agentRunStateSchema = z.enum(["created", "starting", "running", "waiting_for_input", "completed", "failed", "interrupted", "unknown"]);
export type AgentRunState = z.infer<typeof agentRunStateSchema>;
export const agentRunSchema = z.object({
  id: z.string(),
  fullId: z.string(),
  agent: z.string(),
  project: z.string(),
  state: agentRunStateSchema,
  stateReason: z.string(),
  inputHint: z.enum(["permission", "turn_done", "stalled"]).nullable().optional(),
  promptExcerpt: z.string().nullable().optional(),
  destructivePrompt: z.boolean().nullable().optional(),
  commitRequest: z.boolean().nullable().optional(),
  commitApprovalSession: z.boolean().optional(),
  conflictResolution: z.boolean().optional(),
  conflictsApplied: z.boolean().optional(),
  limitReached: z.boolean().optional(),
  handoffFrom: z.string().nullable().optional(),
  handoffTo: z.string().nullable().optional(),
  isolated: z.boolean().optional(),
  branch: z.string().nullable().optional(),
  worktreePath: z.string().nullable().optional(),
  review: z.object({ decision: z.enum(["accepted", "discarded"]), at: z.string() }).nullable().optional(),
  mergedAt: z.string().nullable().optional(),
  autoChecks: z.boolean().optional(),
  autonomy: z.literal("auto").nullable().optional(),
  checks: z.array(z.object({ label: z.string(), exitCode: z.number().int().nullable(), timedOut: z.boolean() })).optional(),
  startedAt: z.string(),
  terminalId: z.string(),
  task: z.string()
});
export type AgentRun = z.infer<typeof agentRunSchema>;
export const agentRunsResponseSchema = z.object({
  runs: z.array(agentRunSchema),
  availableAgents: z.record(z.boolean())
});
export const agentPermissionSchema = z.object({
  id: z.string(),
  tool: z.string(),
  text: z.string(),
  blocked: z.string().nullable(),
  careful: z.boolean()
});
export type AgentPermission = z.infer<typeof agentPermissionSchema>;
export const agentAnswersSchema = z.object({ enabled: z.boolean() });
const ciStateSchema = z.enum(["none", "running", "passed", "failed"]);
export const pullRequestSchema = z.object({
  repository: z.string(),
  number: z.number().int().positive(),
  title: z.string(),
  url: z.string().url(),
  branch: z.string(),
  draft: z.boolean(),
  ci: ciStateSchema,
  failedChecks: z.array(z.string()),
  review: z.enum(["none", "required", "approved", "changes_requested"]),
  conflicting: z.boolean(),
  updatedAt: z.string()
});
export type PullRequest = z.infer<typeof pullRequestSchema>;
export const pullStatusSchema = z.object({ enabled: z.boolean(), checkedAt: z.string().nullable(), failed: z.boolean(), pulls: z.array(pullRequestSchema) });
export type PullStatus = z.infer<typeof pullStatusSchema>;
export const agentSessionSchema = z.object({
  pid: z.number().int().positive(),
  agent: z.string(),
  project: z.string(),
  cwd: z.string(),
  branch: z.string().nullable(),
  changedFiles: z.number().int().nonnegative().nullable(),
  state: z.enum(["needs_you", "working", "done", "open", "unknown"]),
  since: z.string().nullable(),
  startedAt: z.string(),
  task: z.string().nullable(),
  question: z.string().nullable(),
  permission: agentPermissionSchema.nullable(),
  conflict: z.object({ agents: z.array(z.string()), files: z.array(z.string()) }).nullable(),
  pull: z.object({ number: z.number().int().positive(), ci: ciStateSchema }).nullable()
});
export type AgentSession = z.infer<typeof agentSessionSchema>;
export const agentSessionsResponseSchema = z.object({ sessions: z.array(agentSessionSchema) });
export const agentTurnReportSchema = z.object({
  message: z.string().nullable(),
  since: z.string().nullable(),
  compared: z.boolean(),
  branch: z.string(),
  branchChanged: z.boolean(),
  commits: z.array(z.string()),
  files: z.array(z.object({ path: z.string(), added: z.number().nullable(), deleted: z.number().nullable(), wasDirty: z.boolean() })),
  hiddenFiles: z.number().int().nonnegative(),
  reverted: z.array(z.string()),
  checks: z.array(z.object({ command: z.string(), passed: z.boolean().nullable(), outdated: z.boolean() }))
});
export type AgentTurnReport = z.infer<typeof agentTurnReportSchema>;
export const agentHistoryTurnSchema = z.object({
  agent: z.string(),
  project: z.string(),
  branch: z.string(),
  task: z.string().nullable(),
  startedAt: z.string(),
  endedAt: z.string(),
  compared: z.boolean(),
  commits: z.array(z.string()),
  commitCount: z.number().int().nonnegative(),
  files: z.number().int().nonnegative(),
  checks: z.array(z.object({ command: z.string(), passed: z.boolean().nullable() }))
});
export type AgentHistoryTurn = z.infer<typeof agentHistoryTurnSchema>;
export const agentHistoryDaySchema = z.object({ enabled: z.boolean(), date: z.string(), today: z.string(), turns: z.array(agentHistoryTurnSchema) });
export type AgentHistoryDay = z.infer<typeof agentHistoryDaySchema>;
export const agentUsageSchema = z.object({
  agent: z.string(),
  windows: z.array(z.object({ label: z.enum(["5h", "7d"]), usedPercent: z.number(), resetsAt: z.string() })),
  updatedAt: z.string()
});
export type AgentUsage = z.infer<typeof agentUsageSchema>;
export const agentUsageResponseSchema = z.object({ usage: z.array(agentUsageSchema) });
export const agentHooksSchema = z.object({
  agent: z.enum(["claude", "codex", "opencode", "agy"]),
  status: z.enum(["installed", "outdated", "missing", "unreadable", "absent"]),
  path: z.string().nullable(),
  backup: z.string().nullable()
});
export const agentHooksResponseSchema = z.object({ agents: z.array(agentHooksSchema) });
export type AgentHooks = z.infer<typeof agentHooksSchema>;
export const agentRunReportSchema = z.object({
  run: agentRunSchema,
  git: z.object({
    isGit: z.boolean(),
    branch: z.string(),
    baselineBranch: z.string(),
    headMoved: z.boolean(),
    commitsCreated: z.array(z.string()),
    changedBySession: z.array(z.string()),
    touchedPreexisting: z.array(z.string()),
    committedFiles: z.array(z.string()),
    noLongerDirty: z.array(z.string()),
    preexistingUntouchedCount: z.number().int().nonnegative(),
    lineStats: z.array(z.object({ path: z.string(), added: z.number().nullable(), deleted: z.number().nullable() }))
  }),
  agentClaims: z.object({
    files: z.array(z.string()),
    checks: z.array(z.object({ command: z.string(), result: z.string() })),
    failures: z.array(z.string()),
    decisions: z.array(z.string())
  }).nullable(),
  claimMismatch: z.unknown(),
  notes: z.array(z.string()),
  terminalTail: z.string()
});
export type AgentRunReport = z.infer<typeof agentRunReportSchema>;
export const agentRunDiffSchema = z.object({ path: z.string(), diff: z.string(), truncated: z.boolean() });
export type AgentRunDiff = z.infer<typeof agentRunDiffSchema>;
export const agentRunReviewResponseSchema = z.object({
  run: agentRunSchema,
  outcome: z.object({
    decision: z.enum(["accepted", "discarded"]),
    branch: z.string().nullable().optional(),
    worktreePath: z.string().nullable().optional(),
    committed: z.object({ commit: z.string(), branch: z.string(), mergeCommand: z.string() }).nullable().optional(),
    result: z.object({ restored: z.array(z.string()), skipped: z.array(z.string()), backupDir: z.string().nullable() }).optional()
  })
});
export const agentRunChecksSchema = z.object({ checks: z.array(z.object({ id: z.string(), label: z.string() })) });
export const agentRunCheckResultSchema = z.object({
  id: z.string(),
  exitCode: z.number().int().nullable(),
  timedOut: z.boolean(),
  durationMs: z.number().int().nonnegative(),
  output: z.string()
});
export type AgentRunCheckResult = z.infer<typeof agentRunCheckResultSchema>;
export type AgentRunReviewResponse = z.infer<typeof agentRunReviewResponseSchema>;

export const protocolListItemSchema = z.object({
  id: z.string(),
  name: z.string(),
  phrases: z.array(z.string())
});
export const protocolsResponseSchema = z.object({
  builtin: z.array(protocolListItemSchema),
  custom: z.array(protocolListItemSchema.extend({
    steps: z.array(z.object({ tool: z.string(), input: z.unknown() }))
  }))
});
export type ProtocolsResponse = z.infer<typeof protocolsResponseSchema>;
export const customProtocolRunSchema = z.object({
  message: z.string(),
  done: z.number().int().nonnegative(),
  total: z.number().int().nonnegative(),
  ok: z.boolean()
});

export const protocolOutcomeSchema = z.object({
  success: z.boolean(),
  protocol: z.string(),
  message: z.string(),
  actionsTaken: z.array(z.string())
});
export type ProtocolOutcome = z.infer<typeof protocolOutcomeSchema>;


export const gitFileSchema = z.object({
  path: z.string(),
  originalPath: z.string().nullable(),
  index: z.string(),
  worktree: z.string(),
  staged: z.boolean(),
  unstaged: z.boolean(),
  untracked: z.boolean(),
  conflicted: z.boolean()
});
export type GitFile = z.infer<typeof gitFileSchema>;

export const gitStatusSchema = z.object({
  branch: z.string().nullable(),
  upstream: z.string().nullable(),
  ahead: z.number().int().nonnegative(),
  behind: z.number().int().nonnegative(),
  detached: z.boolean(),
  operation: z.string().nullable().optional(),
  files: z.array(gitFileSchema),
  truncated: z.boolean()
});
export type GitStatus = z.infer<typeof gitStatusSchema>;

export const gitDiffSchema = z.object({ path: z.string(), diff: z.string(), truncated: z.boolean() });
export type GitDiff = z.infer<typeof gitDiffSchema>;

export const gitCommitSchema = z.object({ hash: z.string(), summary: z.string() });
export type GitCommit = z.infer<typeof gitCommitSchema>;

export const gitPathsInputSchema = z.object({
  repo: z.string().trim().min(1).optional(),
  paths: z.array(z.string().min(1).max(1_000)).max(2_000)
});
export type GitPathsInput = z.infer<typeof gitPathsInputSchema>;

export const gitCommitInputSchema = z.object({
  repo: z.string().trim().min(1).optional(),
  message: z.string().trim().min(1).max(5_000)
});
export type GitCommitInput = z.infer<typeof gitCommitInputSchema>;

export const gitStageResultSchema = z.object({ ok: z.boolean(), skipped: z.array(z.string()) });
export type GitStageResult = z.infer<typeof gitStageResultSchema>;

export const gitLogEntrySchema = z.object({
  hash: z.string(),
  shortHash: z.string(),
  author: z.string(),
  date: z.string(),
  subject: z.string()
});
export type GitLogEntry = z.infer<typeof gitLogEntrySchema>;

export const gitLogSchema = z.object({ entries: z.array(gitLogEntrySchema), hasMore: z.boolean() });
export type GitLog = z.infer<typeof gitLogSchema>;

export const gitCommitFilesSchema = z.object({
  hash: z.string(),
  files: z.array(z.object({ status: z.string(), path: z.string() }))
});
export type GitCommitFiles = z.infer<typeof gitCommitFilesSchema>;

export const gitBranchSchema = z.object({ name: z.string(), current: z.boolean(), upstream: z.string().nullable() });
export type GitBranch = z.infer<typeof gitBranchSchema>;

export const gitBranchesSchema = z.object({ branches: z.array(gitBranchSchema) });

export const gitSyncResultSchema = z.object({ output: z.string() });
export type GitSyncResult = z.infer<typeof gitSyncResultSchema>;

export const gitTreeEntrySchema = z.object({
  name: z.string(),
  path: z.string(),
  kind: z.enum(["directory", "file", "link"]),
  status: z.enum(["clean", "modified", "new", "ignored"]),
  sizeBytes: z.number().nullable()
});
export type GitTreeEntry = z.infer<typeof gitTreeEntrySchema>;

export const gitTreeSchema = z.object({ path: z.string(), entries: z.array(gitTreeEntrySchema), truncated: z.boolean() });
export type GitTree = z.infer<typeof gitTreeSchema>;

export const gitPreviewSchema = z.object({ path: z.string(), content: z.string(), truncated: z.boolean() });
export type GitPreview = z.infer<typeof gitPreviewSchema>;

export const generatedMediaSchema = z.object({
  id: z.string(),
  providerId: z.enum(["openai", "gemini"]),
  model: z.string(),
  kind: z.enum(["image", "audio", "video"]),
  status: z.enum(["pending", "completed", "failed"]),
  createdAt: z.string(),
  mimeType: z.string().nullable(),
  error: z.string().nullable(),
  sessionId: z.string().nullable(),
  sourceMessageId: z.string().nullable().optional()
});
export type GeneratedMedia = z.infer<typeof generatedMediaSchema>;
export const generatedMediaListSchema = z.object({ items: z.array(generatedMediaSchema) });
export const generateMediaInputSchema = z.object({
  providerId: z.enum(["openai", "gemini"]),
  model: z.string().min(1).max(160),
  prompt: z.string().trim().min(1).max(4000),
  sessionId: z.string().optional(),
  sourceMessageId: z.string().optional(),
  voice: z.string().min(1).max(80).optional()
});
