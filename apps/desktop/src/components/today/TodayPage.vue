<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, ref } from "vue";
import type { Confirmation, MediaAction, Project, Task, TodaySummary, VoiceState } from "@lumard/contracts";
import DecisionBand from "../shell/DecisionBand.vue";
import AgentTimeline from "./AgentTimeline.vue";
import FileChangesWidget from "./FileChangesWidget.vue";
import SitrepWidget from "./SitrepWidget.vue";
import { clockLabel } from "../../composables/useToday.js";
import { missionCode } from "../../lib/format.js";

type QuickCaptureKind = "task" | "note";
type LogKind = "aviso" | "fala" | "decisão" | "lembrete";
interface LogEntry { at: string; kind: LogKind; text: string; detail?: string | undefined; code?: string | undefined; outcome?: "GO" | "NO-GO" | undefined; reminderId?: string | undefined; turnId?: string | undefined; alertId?: string | undefined; alertFeedback?: "useful" | "later" | "irrelevant" | null | undefined }

const props = defineProps<{
  openTasks: Task[];
  completedToday: Task[];
  projects: Project[];
  taskForm: { priority: Task["priority"]; projectId: string };
  taskProjectName: (task: Task) => string;
  sessionDate: (value: string) => string;
  quickCaptureKind: QuickCaptureKind;
  quickCaptureText: string;
  quickCaptureDetails: string;
  day: TodaySummary | null;
  dayError: string;
  pendingConfirmations: Confirmation[];
  earState: VoiceState;
  earOnline: boolean;
  localControl: boolean;
}>();

const emit = defineEmits<{
  "update:quickCaptureKind": [value: QuickCaptureKind];
  "update:quickCaptureText": [value: string];
  "update:quickCaptureDetails": [value: string];
  create: [];
  toggle: [task: Task];
  "open-tasks": [];
  "open-infra": [];
  "open-hud": [];
  "open-agents": [];
  "see-decisions": [];
  media: [action: MediaAction];
  confirm: [confirmation: Confirmation];
  reject: [id: string];
  "cancel-reminder": [id: string];
  "rate-alert": [id: string, verdict: "useful" | "later" | "irrelevant"];
"delete-turn": [id: string];
  talk: [];
  "toggle-mute": [];
}>();

const voiceLabel = computed(() => {
  if (!props.earOnline) return t("voice.earOff");
  return { idle: t("voice.sayLumard"), listening: t("voice.listening"), thinking: t("voice.thinking"), speaking: t("voice.speaking"), muted: t("voice.muted") }[props.earState];
});

const now = computed(() => new Date());

const entries = computed<LogEntry[]>(() => {
  const list: LogEntry[] = [];
  for (const alert of props.day?.alerts ?? []) {
    list.push({ at: alert.at, kind: "aviso", text: alert.title ?? t("today.alert"), detail: alert.body ?? undefined, alertId: alert.id, alertFeedback: alert.feedback });
  }
  for (const turn of props.day?.turns ?? []) {
    list.push({ at: turn.at, kind: "fala", text: `“${turn.text}”`, detail: turn.channel === "voice" ? t("today.byVoice") : turn.channel === "telegram" ? t("today.byTelegram") : undefined, code: turn.project ? missionCode(turn.project) : undefined, turnId: turn.id });
  }
  for (const reminder of props.day?.reminders ?? []) {
    list.push({ at: reminder.dueAt, kind: "lembrete", text: reminder.text, reminderId: reminder.id });
  }
  for (const decision of props.day?.decisions ?? []) {
    if (decision.at) list.push({ at: decision.at, kind: "decisão", text: decision.description, outcome: decision.outcome });
  }
  return list.sort((left, right) => right.at.localeCompare(left.at));
});

const shownEvents = 6;
const allEvents = ref(false);
const visibleEntries = computed(() => (allEvents.value ? entries.value : entries.value.slice(0, shownEvents)));
const feedbackChoices = [["useful", "today.useful"], ["later", "today.later"], ["irrelevant", "today.irrelevant"]] as const;

function entryLabel(entry: LogEntry): string {
  if (entry.kind === "aviso") return t("today.alert");
  if (entry.kind === "fala") return t("today.youSaid");
  if (entry.kind === "lembrete") return t("today.reminder");
  return entry.outcome === "GO" ? t("decision.approved") : t("today.rejected");
}
</script>

<template>
  <div class="today">
    <DecisionBand :pending="pendingConfirmations" mascot @confirm="emit('confirm', $event)" @reject="emit('reject', $event)" @see-all="emit('see-decisions')" />
    <AgentTimeline :local-control="localControl" @open="emit('open-agents')" />

    <div class="page-columns">
      <section class="ruled" :aria-label="t('today.priorities')">
        <header><h2>{{ t("today.priorities") }}</h2><button type="button" class="action-link" @click="emit('open-tasks')">{{ t("today.seeAll") }}</button></header>
        <ul v-if="openTasks.length || completedToday.length" class="priorities">
          <li v-for="task in openTasks" :key="task.id" :class="{ high: task.priority === 'high' }">
            <input type="checkbox" class="check" :checked="false" :aria-label="t('today.completeNamed', { title: task.title })" @change="emit('toggle', task)" />
            <p :title="task.title">{{ task.title }}</p>
            <span>{{ taskProjectName(task) }}<template v-if="task.priority === 'high'">{{ t("today.highSuffix") }}</template></span>
          </li>
          <li v-for="task in completedToday" :key="task.id" class="finished">
            <input type="checkbox" class="check" checked :aria-label="t('today.reopenNamed', { title: task.title })" @change="emit('toggle', task)" />
            <p :title="task.title">{{ task.title }}</p>
            <time>{{ clockLabel(task.updatedAt) }}</time>
          </li>
        </ul>
        <p v-else class="quiet">{{ t("today.noTasks") }}</p>
        <form class="capture" @submit.prevent="emit('create')">
          <select :value="quickCaptureKind" :aria-label="t('today.captureKind')" @change="emit('update:quickCaptureKind', ($event.target as HTMLSelectElement).value === 'note' ? 'note' : 'task')"><option value="task">{{ t("today.task") }}</option><option value="note">{{ t("today.idea") }}</option></select>
          <input :value="quickCaptureText" required maxlength="180" :placeholder="quickCaptureKind === 'task' ? t('today.taskPlaceholder') : t('today.ideaPlaceholder')" :aria-label="quickCaptureKind === 'task' ? t('today.newTask') : t('today.newIdea')" @input="emit('update:quickCaptureText', ($event.target as HTMLInputElement).value)" />
          <select v-if="quickCaptureKind === 'task'" v-model="taskForm.projectId" :aria-label="t('today.taskProject')"><option value="">{{ t("tasks.personal") }}</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select>
          <button type="submit" class="action-primary">{{ quickCaptureKind === "task" ? t("today.createTask") : t("today.saveIdea") }}</button>
        </form>
      </section>

      <section class="ruled" :aria-label="t('today.eventsLabel')">
        <header><h2>{{ t("today.events") }}</h2><button v-if="entries.length > shownEvents" type="button" class="action-link" :aria-expanded="allEvents" @click="allEvents = !allEvents">{{ allEvents ? t("common.showLess") : t("today.seeAllCount", { count: entries.length }) }}</button></header>
        <ol v-if="entries.length" class="events">
          <li v-for="entry in visibleEntries" :key="`${entry.kind}-${entry.at}-${entry.text}`">
            <time>{{ clockLabel(entry.at) }}</time>
            <div>
              <b :class="[entry.kind, entry.outcome === 'NO-GO' ? 'refused' : entry.outcome === 'GO' ? 'approved' : '']">{{ entryLabel(entry) }}<template v-if="entry.code">, {{ entry.code }}</template></b>
              <p>{{ entry.text }}</p>
              <small v-if="entry.detail">{{ entry.detail }}</small>
              <span v-if="entry.alertId || entry.reminderId || entry.turnId" class="event-actions">
                <template v-if="entry.alertId"><button v-for="choice in feedbackChoices" :key="choice[0]" type="button" class="action-link" :aria-pressed="entry.alertFeedback === choice[0]" @click="emit('rate-alert', entry.alertId!, choice[0])">{{ t(choice[1]) }}</button></template>
                <button v-if="entry.reminderId && Date.parse(entry.at) > now.getTime()" type="button" class="action-link" @click="emit('cancel-reminder', entry.reminderId)">{{ t("today.cancelReminder") }}</button>
                <button v-if="entry.turnId" type="button" class="action-link" :aria-label="t('today.deleteNamed', { text: entry.text })" @click="emit('delete-turn', entry.turnId)">{{ t("common.erase") }}</button>
              </span>
            </div>
          </li>
        </ol>
        <p v-else class="quiet">{{ t("today.noEvents") }}</p>
        <p v-if="dayError" class="page-error" role="status">{{ dayError }}</p>
      </section>
    </div>

    <div class="page-columns three">
      <SitrepWidget :refresh-key="day" @open-infra="emit('open-infra')" />
      <section class="ruled" :aria-label="t('today.voiceAndMusic')">
        <header><h2>{{ t("today.voiceAndMusic") }}</h2></header>
        <div class="line"><p>{{ voiceLabel }}</p><button type="button" class="action-secondary" :disabled="!earOnline" @click="emit('talk')">{{ earState === "speaking" ? t("voice.interrupt") : t("voice.talk") }}</button></div>
        <div class="line links"><button type="button" class="action-link" :disabled="!earOnline" @click="emit('toggle-mute')">{{ earState === "muted" ? t("voice.micOn") : t("voice.micOff") }}</button><button type="button" class="action-link" @click="emit('open-hud')">{{ t("voice.fullScreen") }}</button></div>
        <div v-if="day?.nowPlaying" class="line">
          <p class="track"><b>{{ day.nowPlaying.title }}</b><small>{{ day.nowPlaying.artist }}</small></p>
          <div class="media" role="group" :aria-label="t('today.spotifyControls')">
            <button type="button" class="icon-button" :aria-label="t('today.previousTrack')" @click="emit('media', 'previous')"><i class="icon-[lucide--skip-back]" /></button>
            <button type="button" class="icon-button" :aria-label="day.nowPlaying.playing ? t('focus.pause') : t('today.play')" @click="emit('media', day.nowPlaying.playing ? 'pause' : 'resume')"><i :class="day.nowPlaying.playing ? 'icon-[lucide--pause]' : 'icon-[lucide--play]'" /></button>
            <button type="button" class="icon-button" :aria-label="t('today.nextTrack')" @click="emit('media', 'next')"><i class="icon-[lucide--skip-forward]" /></button>
          </div>
        </div>
        <p v-else class="line quiet">{{ t("today.spotifyClosed") }}</p>
      </section>
      <FileChangesWidget :refresh-key="day" :session-date="sessionDate" />
    </div>
  </div>
</template>

<style scoped>
.priorities, .events { margin: 0; padding: 0; list-style: none; }
.priorities li { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; gap: 13px; align-items: center; min-height: 44px; border-bottom: 1px solid var(--rule); }
.priorities li:hover { background: var(--surface-1); }
.priorities p { margin: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.priorities span, .priorities time { color: var(--text-dim); font-size: 14px; }
.high p { font-weight: 600; }
.finished p { color: var(--text-dim); text-decoration: line-through; }
.capture { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 12px; }
.capture input { flex: 1 1 200px; min-width: 0; }
.capture select { flex: 0 1 auto; max-width: 160px; }
.events li { display: grid; grid-template-columns: 52px minmax(0, 1fr); padding: 11px 0; border-bottom: 1px solid var(--rule); }
.events time { padding-top: 1px; color: var(--text-dim); font: 13px/1.5 var(--font-mono); font-variant-numeric: tabular-nums; }
.events b { font-weight: 500; }
.events p { margin: 0; overflow-wrap: anywhere; }
.events small { display: -webkit-box; overflow: hidden; color: var(--text-dim); font-size: 14px; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
.aviso { color: var(--warn); }
.lembrete { color: var(--suggest); }
.approved { color: var(--ok); }
.refused { color: var(--text-dim); }
.event-actions { display: flex; flex-wrap: wrap; gap: 4px 16px; margin-top: 4px; }
.line { display: flex; align-items: center; justify-content: space-between; gap: 14px; min-height: 44px; margin: 0; padding: 8px 0; border-bottom: 1px solid var(--rule); }
.line p { min-width: 0; margin: 0; }
.links { justify-content: flex-start; gap: 20px; }
.track b, .track small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.track b { font-weight: 500; }
.track small { color: var(--text-dim); font-size: 14px; }
.media { display: flex; flex: none; }
</style>
