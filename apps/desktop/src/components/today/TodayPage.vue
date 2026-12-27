<script setup lang="ts">
import { computed } from "vue";
import type { Confirmation, MediaAction, Project, Task, TodaySummary, VoiceState } from "@lumard/contracts";
import EnaMask from "../voice/EnaMask.vue";
import FileChangesWidget from "./FileChangesWidget.vue";
import SitrepWidget from "./SitrepWidget.vue";
import { clockLabel } from "../../composables/useToday.js";
import { missionCode } from "../../lib/format.js";

type QuickCaptureKind = "task" | "note";
type LogKind = "aviso" | "fala" | "decisão" | "lembrete";
interface LogEntry { at: string; kind: LogKind; text: string; detail?: string | undefined; code?: string | undefined; outcome?: "GO" | "NO-GO" | undefined; reminderId?: string | undefined; turnId?: string | undefined; alertId?: string | undefined; alertFeedback?: "useful" | "later" | "irrelevant" | null | undefined; weight: 1 | 2 | 3 }

const props = defineProps<{
  todayLabel: string;
  todayStats: { open: number; high: number; completedToday: number; projects: number };
  openTasks: Task[];
  completedToday: Task[];
  projects: Project[];
  taskForm: { priority: Task["priority"]; projectId: string };
  taskProjectName: (task: Task) => string;
  taskPriorityLabel: (priority: Task["priority"]) => string;
  sessionDate: (value: string) => string;
  quickCaptureKind: QuickCaptureKind;
  quickCaptureText: string;
  quickCaptureDetails: string;
  day: TodaySummary | null;
  dayError: string;
  pendingConfirmations: Confirmation[];
  earState: VoiceState;
  earOnline: boolean;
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
  media: [action: MediaAction];
  confirm: [confirmation: Confirmation];
  reject: [id: string];
  "cancel-reminder": [id: string];
  "rate-alert": [id: string, verdict: "useful" | "later" | "irrelevant"];
"delete-turn": [id: string];
  talk: [];
  "toggle-mute": [];
}>();

const rulerStart = 8;
const rulerHours = 12;
const voiceLabel = computed(() => {
  if (!props.earOnline) return "ouvido offline";
  return { idle: "diga “Lumard”", listening: "ouvindo", thinking: "pensando", speaking: "falando", muted: "microfone mudo" }[props.earState];
});

/** Where an instant falls on the fixed 08h–20h ruler, as a 0–100 percentage. */
function rulerPosition(iso: string | Date): number {
  const date = typeof iso === "string" ? new Date(iso) : iso;
  const hours = date.getHours() + date.getMinutes() / 60;
  return Math.min(100, Math.max(0, ((hours - rulerStart) / rulerHours) * 100));
}

const now = computed(() => new Date());
const nowPosition = computed(() => rulerPosition(now.value));

const entries = computed<LogEntry[]>(() => {
  const list: LogEntry[] = [];
  for (const alert of props.day?.alerts ?? []) {
    list.push({ at: alert.at, kind: "aviso", text: alert.title ?? "Aviso", detail: alert.body ?? undefined, alertId: alert.id, alertFeedback: alert.feedback, weight: 1 });
  }
  for (const turn of props.day?.turns ?? []) {
    list.push({ at: turn.at, kind: "fala", text: `“${turn.text}”`, detail: turn.channel === "voice" ? "por voz" : turn.channel === "telegram" ? "pelo Telegram" : undefined, code: turn.project ? missionCode(turn.project) : undefined, turnId: turn.id, weight: 1 });
  }
  for (const reminder of props.day?.reminders ?? []) {
    list.push({ at: reminder.dueAt, kind: "lembrete", text: reminder.text, reminderId: reminder.id, weight: 2 });
  }
  for (const decision of props.day?.decisions ?? []) {
    if (decision.at) list.push({ at: decision.at, kind: "decisão", text: decision.description, outcome: decision.outcome, weight: 2 });
  }
  return list.sort((left, right) => left.at.localeCompare(right.at));
});

const nowIndex = computed(() => entries.value.findIndex((entry) => new Date(entry.at) > now.value));
const kindIcon: Record<string, string> = { aviso: "fa-triangle-exclamation", fala: "fa-comment-dots", lembrete: "fa-bell", "decisão": "fa-code-branch" };
const feedbackChoices = [["useful", "útil"], ["later", "depois"], ["irrelevant", "irrelevante"]] as const;
const weekday = computed(() => {
  const name = new Intl.DateTimeFormat("pt-BR", { weekday: "long" }).format(now.value);
  return name.charAt(0).toUpperCase() + name.slice(1);
});
const dateLine = computed(() => new Intl.DateTimeFormat("pt-BR", { day: "numeric", month: "long" }).format(now.value));
</script>

<template>
  <div class="log-page">
    <header class="log-head">
      <div class="log-date">
        <h1>{{ weekday }}</h1>
        <p>{{ dateLine }}</p>
      </div>
    </header>

    <section class="log-section log-priority" aria-label="Próximas ações">
      <header><div><h2>O que fazer agora</h2><p>Três tarefas em destaque. A lista completa está a um clique.</p></div><button type="button" class="log-link" @click="emit('open-tasks')">todas as tarefas <i class="fa-solid fa-arrow-right" aria-hidden="true" /></button></header>
      <ul v-if="openTasks.length" class="log-tasks">
        <li v-for="task in openTasks" :key="task.id">
          <button class="log-check" type="button" :aria-label="`Concluir ${task.title}`" @click="emit('toggle', task)" />
          <p>{{ task.title }}<small>{{ taskProjectName(task) }}<template v-if="task.priority === 'high'"> · prioridade alta</template></small></p>
        </li>
      </ul>
      <p v-else class="log-quiet">Nenhuma tarefa aberta. Registre uma abaixo ou converse com o Lumard para decidir o próximo passo.</p>
      <form class="log-capture" @submit.prevent="emit('create')">
        <div class="log-capture-kind" role="radiogroup" aria-label="Tipo de captura">
          <button type="button" role="radio" :aria-checked="quickCaptureKind === 'task'" :class="{ active: quickCaptureKind === 'task' }" @click="emit('update:quickCaptureKind', 'task')"><i class="fa-solid fa-square-check" aria-hidden="true" /> tarefa</button>
          <button type="button" role="radio" :aria-checked="quickCaptureKind === 'note'" :class="{ active: quickCaptureKind === 'note' }" @click="emit('update:quickCaptureKind', 'note')"><i class="fa-solid fa-lightbulb" aria-hidden="true" /> ideia</button>
        </div>
        <input :value="quickCaptureText" required maxlength="180" :placeholder="quickCaptureKind === 'task' ? 'Registrar uma próxima ação…' : 'Registrar uma ideia…'" :aria-label="quickCaptureKind === 'task' ? 'Nova tarefa' : 'Nova ideia'" @input="emit('update:quickCaptureText', ($event.target as HTMLInputElement).value)" />
        <select v-if="quickCaptureKind === 'task'" v-model="taskForm.projectId" aria-label="Projeto da tarefa"><option value="">pessoal</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select>
        <button type="submit" class="log-go"><i class="fa-solid fa-plus" aria-hidden="true" /> registrar</button>
      </form>
      <ul v-if="completedToday.length" class="log-done">
        <li v-for="task in completedToday" :key="task.id"><time>{{ clockLabel(task.updatedAt) }}</time><p>{{ task.title }}</p></li>
      </ul>
    </section>

    <div class="log-body">
      <section class="log-column" aria-label="Log do dia">
        <details class="log-history">
          <summary><span>Atividade do dia</span><small>{{ entries.length }} {{ entries.length === 1 ? "registro" : "registros" }}</small></summary>
          <div class="log-ruler" role="img" aria-label="Régua do dia">
            <span v-for="hour in rulerHours + 1" :key="hour" class="log-tick" :style="{ left: `${((hour - 1) / rulerHours) * 100}%` }"><small v-if="(hour - 1) % 2 === 0">{{ String(rulerStart + hour - 1).padStart(2, "0") }}</small></span>
            <span v-for="entry in entries" :key="`dot-${entry.kind}-${entry.at}`" :class="['log-dot', `w${entry.weight}`, entry.kind]" :style="{ left: `${rulerPosition(entry.at)}%` }" :title="`${clockLabel(entry.at)} · ${entry.text}`" />
            <span class="log-now" :style="{ left: `${nowPosition}%` }"><small>agora</small></span>
          </div>
        <ol v-if="entries.length" class="log-entries">
          <template v-for="(entry, index) in entries" :key="`${entry.kind}-${entry.at}`">
            <li v-if="index === nowIndex" class="log-entry log-entry-now"><time>{{ clockLabel(now.toISOString()) }}</time><span class="log-dot-inline now" /><span class="log-kind"><i class="fa-solid fa-location-crosshairs log-kind-icon" aria-hidden="true" />agora</span><p /></li>
            <li :class="['log-entry', entry.kind, { future: new Date(entry.at) > now }]">
              <time>{{ clockLabel(entry.at) }}</time>
              <span :class="['log-dot-inline', `w${entry.weight}`]" />
              <span class="log-kind"><i class="fa-solid log-kind-icon" :class="kindIcon[entry.kind] ?? 'fa-circle'" aria-hidden="true" />{{ entry.kind }}</span>
              <p><code v-if="entry.code" class="log-code">{{ entry.code }}</code><b v-if="entry.outcome" :class="['log-outcome', entry.outcome === 'GO' ? 'go' : 'nogo']">{{ entry.outcome === "GO" ? "Confirmado" : "Cancelado" }}</b>{{ entry.text }}<small v-if="entry.detail">{{ entry.detail }}</small><span v-if="entry.alertId" class="log-alert-feedback"><button v-for="choice in feedbackChoices" :key="choice[0]" type="button" class="log-link" :aria-pressed="entry.alertFeedback === choice[0]" @click="emit('rate-alert', entry.alertId, choice[0])">{{ choice[1] }}</button></span><button v-if="entry.reminderId" type="button" class="log-link log-cancel" @click="emit('cancel-reminder', entry.reminderId)">cancelar</button><button v-if="entry.turnId" type="button" class="log-link log-cancel" :aria-label="`Excluir ${entry.text}`" @click="emit('delete-turn', entry.turnId)">excluir</button></p>
            </li>
          </template>
          <li v-if="nowIndex === -1" class="log-entry log-entry-now"><time>{{ clockLabel(now.toISOString()) }}</time><span class="log-dot-inline now" /><span class="log-kind">agora</span><p /></li>
        </ol>
        <p v-else class="log-quiet">Nenhuma atividade registrada hoje.</p>
        <p v-if="dayError" class="log-error" role="status">{{ dayError }}</p>
        </details>
      </section>

      <aside class="log-margin" aria-label="Margem do dia">
        <section class="margin-voice">
          <button type="button" class="margin-ignition" :disabled="!earOnline" :aria-label="earState === 'speaking' ? 'Interromper e ouvir' : 'Falar com o Lumard'" @click="emit('talk')">
            <EnaMask :stage="earOnline ? earState : 'offline'" :size="84" />
          </button>
          <div>
            <p class="margin-voice-state">{{ voiceLabel }}</p>
            <button type="button" class="log-link" :disabled="!earOnline" @click="emit('toggle-mute')">{{ earState === "muted" ? "religar microfone" : "mutar microfone" }}</button> <button type="button" class="log-link" @click="emit('open-hud')">tela cheia</button>
          </div>
        </section>

        <details class="margin-details"><summary>Estado da máquina e protocolos</summary><SitrepWidget :refresh-key="day" @open-infra="emit('open-infra')" /></details>

        <section v-if="pendingConfirmations.length" class="margin-block" aria-label="Confirmações pendentes">
          <h2><span class="h-title"><i class="fa-solid fa-circle-check h-icon" aria-hidden="true" />Confirmações pendentes</span> <span class="go-count pending">{{ pendingConfirmations.length }}</span></h2>
          <ul v-if="pendingConfirmations.length" class="margin-go-list">
            <li v-for="item in pendingConfirmations" :key="item.id">
              <p>{{ item.description }}<small v-if="item.risk === 'dangerous'" class="margin-risk">sensível · pede o nome da ação</small></p>
              <div><button type="button" class="log-go" @click="emit('confirm', item)"><i class="fa-solid fa-check" aria-hidden="true" /> Confirmar</button><button type="button" class="log-nogo" @click="emit('reject', item.id)"><i class="fa-solid fa-xmark" aria-hidden="true" /> Cancelar</button></div>
            </li>
          </ul>
        </section>

        <FileChangesWidget :refresh-key="day" :session-date="sessionDate" />

        <section class="margin-block" aria-label="Tocando agora">
          <h2><span class="h-title"><i class="fa-solid fa-music h-icon" aria-hidden="true" />Tocando</span></h2>
          <template v-if="day?.nowPlaying">
            <p class="margin-track"><strong>{{ day.nowPlaying.title }}</strong><span>{{ day.nowPlaying.artist }}</span></p>
            <div class="margin-media" role="group" aria-label="Controles do Spotify">
              <button type="button" aria-label="Faixa anterior" @click="emit('media', 'previous')"><i class="fa-solid fa-backward-step" /></button>
              <button type="button" class="primary" :aria-label="day.nowPlaying.playing ? 'Pausar' : 'Tocar'" @click="emit('media', day.nowPlaying.playing ? 'pause' : 'resume')"><i class="fa-solid" :class="day.nowPlaying.playing ? 'fa-pause' : 'fa-play'" /></button>
              <button type="button" aria-label="Próxima faixa" @click="emit('media', 'next')"><i class="fa-solid fa-forward-step" /></button>
            </div>
          </template>
          <p v-else class="log-quiet">Spotify fechado. “Lumard, toca…”</p>
        </section>
      </aside>
    </div>
  </div>
</template>
