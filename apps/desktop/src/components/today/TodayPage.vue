<script setup lang="ts">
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
  if (!props.earOnline) return "Ouvido desligado";
  return { idle: "Diga “Lumard” para falar", listening: "Ouvindo", thinking: "Pensando", speaking: "Falando", muted: "Microfone mudo" }[props.earState];
});

const now = computed(() => new Date());

const entries = computed<LogEntry[]>(() => {
  const list: LogEntry[] = [];
  for (const alert of props.day?.alerts ?? []) {
    list.push({ at: alert.at, kind: "aviso", text: alert.title ?? "Aviso", detail: alert.body ?? undefined, alertId: alert.id, alertFeedback: alert.feedback });
  }
  for (const turn of props.day?.turns ?? []) {
    list.push({ at: turn.at, kind: "fala", text: `“${turn.text}”`, detail: turn.channel === "voice" ? "por voz" : turn.channel === "telegram" ? "pelo Telegram" : undefined, code: turn.project ? missionCode(turn.project) : undefined, turnId: turn.id });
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
const feedbackChoices = [["useful", "Útil"], ["later", "Depois"], ["irrelevant", "Irrelevante"]] as const;

function entryLabel(entry: LogEntry): string {
  if (entry.kind === "aviso") return "Aviso";
  if (entry.kind === "fala") return "Você disse";
  if (entry.kind === "lembrete") return "Lembrete";
  return entry.outcome === "GO" ? "Aprovado por você" : "Recusado por você";
}
</script>

<template>
  <div class="today">
    <DecisionBand :pending="pendingConfirmations" mascot @confirm="emit('confirm', $event)" @reject="emit('reject', $event)" @see-all="emit('see-decisions')" />
    <AgentTimeline :local-control="localControl" @open="emit('open-agents')" />

    <div class="page-columns">
      <section class="ruled" aria-label="Prioridades">
        <header><h2>Prioridades</h2><button type="button" class="action-link" @click="emit('open-tasks')">Ver todas</button></header>
        <ul v-if="openTasks.length || completedToday.length" class="priorities">
          <li v-for="task in openTasks" :key="task.id" :class="{ high: task.priority === 'high' }">
            <input type="checkbox" class="check" :checked="false" :aria-label="`Concluir ${task.title}`" @change="emit('toggle', task)" />
            <p :title="task.title">{{ task.title }}</p>
            <span>{{ taskProjectName(task) }}<template v-if="task.priority === 'high'">, alta</template></span>
          </li>
          <li v-for="task in completedToday" :key="task.id" class="finished">
            <input type="checkbox" class="check" checked :aria-label="`Reabrir ${task.title}`" @change="emit('toggle', task)" />
            <p :title="task.title">{{ task.title }}</p>
            <time>{{ clockLabel(task.updatedAt) }}</time>
          </li>
        </ul>
        <p v-else class="quiet">Nenhuma tarefa aberta. Escreva a primeira aqui embaixo.</p>
        <form class="capture" @submit.prevent="emit('create')">
          <select :value="quickCaptureKind" aria-label="Tipo de registro" @change="emit('update:quickCaptureKind', ($event.target as HTMLSelectElement).value === 'note' ? 'note' : 'task')"><option value="task">Tarefa</option><option value="note">Ideia</option></select>
          <input :value="quickCaptureText" required maxlength="180" :placeholder="quickCaptureKind === 'task' ? 'Descreva a próxima tarefa' : 'Descreva a ideia'" :aria-label="quickCaptureKind === 'task' ? 'Nova tarefa' : 'Nova ideia'" @input="emit('update:quickCaptureText', ($event.target as HTMLInputElement).value)" />
          <select v-if="quickCaptureKind === 'task'" v-model="taskForm.projectId" aria-label="Projeto da tarefa"><option value="">Pessoal</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select>
          <button type="submit" class="action-primary">{{ quickCaptureKind === "task" ? "Criar tarefa" : "Guardar ideia" }}</button>
        </form>
      </section>

      <section class="ruled" aria-label="Eventos de hoje">
        <header><h2>Eventos</h2><button v-if="entries.length > shownEvents" type="button" class="action-link" :aria-expanded="allEvents" @click="allEvents = !allEvents">{{ allEvents ? "Mostrar menos" : `Ver os ${entries.length}` }}</button></header>
        <ol v-if="entries.length" class="events">
          <li v-for="entry in visibleEntries" :key="`${entry.kind}-${entry.at}-${entry.text}`">
            <time>{{ clockLabel(entry.at) }}</time>
            <div>
              <b :class="[entry.kind, entry.outcome === 'NO-GO' ? 'refused' : entry.outcome === 'GO' ? 'approved' : '']">{{ entryLabel(entry) }}<template v-if="entry.code">, {{ entry.code }}</template></b>
              <p>{{ entry.text }}</p>
              <small v-if="entry.detail">{{ entry.detail }}</small>
              <span v-if="entry.alertId || entry.reminderId || entry.turnId" class="event-actions">
                <template v-if="entry.alertId"><button v-for="choice in feedbackChoices" :key="choice[0]" type="button" class="action-link" :aria-pressed="entry.alertFeedback === choice[0]" @click="emit('rate-alert', entry.alertId!, choice[0])">{{ choice[1] }}</button></template>
                <button v-if="entry.reminderId && Date.parse(entry.at) > now.getTime()" type="button" class="action-link" @click="emit('cancel-reminder', entry.reminderId)">Cancelar lembrete</button>
                <button v-if="entry.turnId" type="button" class="action-link" :aria-label="`Apagar ${entry.text}`" @click="emit('delete-turn', entry.turnId)">Apagar</button>
              </span>
            </div>
          </li>
        </ol>
        <p v-else class="quiet">Nada registrado hoje ainda.</p>
        <p v-if="dayError" class="page-error" role="status">{{ dayError }}</p>
      </section>
    </div>

    <div class="page-columns three">
      <SitrepWidget :refresh-key="day" @open-infra="emit('open-infra')" />
      <section class="ruled" aria-label="Voz e música">
        <header><h2>Voz e música</h2></header>
        <div class="line"><p>{{ voiceLabel }}</p><button type="button" class="action-secondary" :disabled="!earOnline" @click="emit('talk')">{{ earState === "speaking" ? "Interromper" : "Falar" }}</button></div>
        <div class="line links"><button type="button" class="action-link" :disabled="!earOnline" @click="emit('toggle-mute')">{{ earState === "muted" ? "Religar microfone" : "Desligar microfone" }}</button><button type="button" class="action-link" @click="emit('open-hud')">Abrir em tela cheia</button></div>
        <div v-if="day?.nowPlaying" class="line">
          <p class="track"><b>{{ day.nowPlaying.title }}</b><small>{{ day.nowPlaying.artist }}</small></p>
          <div class="media" role="group" aria-label="Controles do Spotify">
            <button type="button" class="icon-button" aria-label="Faixa anterior" @click="emit('media', 'previous')"><i class="icon-[lucide--skip-back]" /></button>
            <button type="button" class="icon-button" :aria-label="day.nowPlaying.playing ? 'Pausar' : 'Tocar'" @click="emit('media', day.nowPlaying.playing ? 'pause' : 'resume')"><i :class="day.nowPlaying.playing ? 'icon-[lucide--pause]' : 'icon-[lucide--play]'" /></button>
            <button type="button" class="icon-button" aria-label="Próxima faixa" @click="emit('media', 'next')"><i class="icon-[lucide--skip-forward]" /></button>
          </div>
        </div>
        <p v-else class="line quiet">O Spotify está fechado.</p>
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
