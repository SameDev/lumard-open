<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import type { FinishFocusInput, FocusOutcome, FocusPreferences, FocusSession, Project, StartFocusInput } from "@lumard/contracts";
import { useVisibleTicker } from "../../composables/useVisibleTicker.js";
import { focusOutcomeLabels, focusPresetLabels, focusStateLabels, formatCountdown, isActiveState, needsResult, secondsLeft } from "../../lib/focus.js";

const props = defineProps<{
  projects: Project[];
  current: FocusSession | null;
  nextStep: string | null;
  history: FocusSession[];
  preferences: FocusPreferences;
  busy: boolean;
}>();

const emit = defineEmits<{
  start: [input: StartFocusInput];
  pause: [id: string];
  resume: [id: string];
  cancel: [id: string];
  finish: [id: string, input: FinishFocusInput];
  preferences: [value: FocusPreferences];
}>();

const tick = useVisibleTicker(1000);
const nowMs = computed(() => { void tick.value; return Date.now(); });
const left = computed(() => (props.current ? secondsLeft(props.current, nowMs.value) : null));
const active = computed(() => props.current !== null && isActiveState(props.current.state));
const awaitingResult = computed(() => props.current !== null && needsResult(props.current));

const form = reactive({ goal: "", projectId: "", preset: "deep" as StartFocusInput["preset"], cycles: "", deadline: "" });
const result = reactive({ outcome: "partial" as FocusOutcome, note: "", nextStep: "" });
const outcomes = Object.keys(focusOutcomeLabels) as FocusOutcome[];
const presets = Object.keys(focusPresetLabels) as Array<keyof typeof focusPresetLabels>;
const confirmingCancel = ref(false);

const projectNameOf = (id: string | null) => props.projects.find((project) => project.id === id)?.name;
const clock = (value: string) => new Date(value).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
const day = (value: string) => new Date(value).toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" });

function submitStart() {
  const goal = form.goal.trim();
  if (!goal) return;
  const cycles = Number.parseInt(form.cycles, 10);
  emit("start", {
    goal,
    preset: form.preset,
    ...(form.projectId ? { projectId: form.projectId } : {}),
    ...(Number.isFinite(cycles) ? { cycles } : {}),
    ...(form.deadline ? { deadline: form.deadline } : {})
  });
}

function submitResult(id: string) {
  emit("finish", id, {
    outcome: result.outcome,
    ...(result.note.trim() ? { note: result.note.trim() } : {}),
    ...(result.nextStep.trim() ? { nextStep: result.nextStep.trim() } : {})
  });
  result.note = "";
  result.nextStep = "";
}

function endNow(id: string) {
  emit("finish", id, {});
}
</script>

<template>
  <div class="focus-hero"><div><h1><i class="fa-solid fa-bullseye h-icon" aria-hidden="true" />Foco</h1><p>Blocos de trabalho com objetivo, pausas e um limite que não se estica. O cronômetro roda no Lumard, mesmo com esta janela fechada.</p></div></div>

  <section v-if="current && (active || awaitingResult)" class="focus-panel focus-live" :class="`state-${current.state}`" aria-live="polite">
    <header class="focus-live-head">
      <span class="focus-state">{{ focusStateLabels[current.state] }}</span>
      <span v-if="active">bloco {{ current.cycle }} de {{ current.cyclesTotal }}</span>
      <span v-if="projectNameOf(current.projectId)"><i class="fa-solid fa-folder" /> {{ projectNameOf(current.projectId) }}</span>
      <span v-if="current.deadlineLocal"><i class="fa-regular fa-clock" /> limite {{ current.deadlineLocal }}</span>
    </header>
    <h2 class="focus-goal">{{ current.goal }}</h2>
    <div v-if="left !== null" class="focus-clock" role="timer">{{ formatCountdown(left) }}</div>

    <div v-if="active" class="focus-actions">
      <button v-if="current.state !== 'paused'" class="panel-action" type="button" :disabled="busy" @click="emit('pause', current.id)"><i class="fa-solid fa-pause" /> Pausar</button>
      <button v-else class="panel-action primary-action" type="button" :disabled="busy" @click="emit('resume', current.id)"><i class="fa-solid fa-play" /> Retomar</button>
      <button class="panel-action" type="button" :disabled="busy" @click="endNow(current.id)"><i class="fa-solid fa-flag-checkered" /> Encerrar</button>
      <button v-if="!confirmingCancel" class="panel-action" type="button" :disabled="busy" @click="confirmingCancel = true"><i class="fa-solid fa-xmark" /> Cancelar</button>
      <button v-else class="panel-action" type="button" :disabled="busy" @click="emit('cancel', current.id); confirmingCancel = false"><i class="fa-solid fa-xmark" /> Cancelar sem registrar</button>
    </div>

    <form v-else class="focus-result" @submit.prevent="submitResult(current.id)">
      <h3>Como foi?</h3>
      <div class="focus-outcomes" role="radiogroup" aria-label="Resultado">
        <label v-for="outcome in outcomes" :key="outcome" :class="{ selected: result.outcome === outcome }"><input v-model="result.outcome" type="radio" name="focus-outcome" :value="outcome" />{{ focusOutcomeLabels[outcome] }}</label>
      </div>
      <label class="focus-field"><span>Observação curta</span><input v-model="result.note" maxlength="1000" placeholder="O que aconteceu?" /></label>
      <label class="focus-field"><span>Próximo passo</span><input v-model="result.nextStep" maxlength="1000" placeholder="Por onde retomar?" /></label>
      <button class="panel-action primary-action" type="submit" :disabled="busy"><i class="fa-solid fa-check" /> Registrar</button>
    </form>
  </section>

  <section v-else class="focus-panel">
    <header class="focus-panel-heading"><h2>Novo bloco</h2></header>
    <p v-if="nextStep" class="focus-next"><i class="fa-solid fa-arrow-right" /> <strong>Da última vez:</strong> {{ nextStep }}</p>
    <form class="focus-form" @submit.prevent="submitStart">
      <label class="focus-field wide"><span>Objetivo</span><input v-model="form.goal" required maxlength="240" placeholder="O que precisa estar pronto no fim do bloco?" /></label>
      <label class="focus-field"><span>Tipo</span><select v-model="form.preset" class="select select-bordered select-sm"><option v-for="preset in presets.filter((item) => item !== 'custom')" :key="preset" :value="preset">{{ focusPresetLabels[preset] }}</option></select></label>
      <label class="focus-field"><span>Projeto</span><select v-model="form.projectId" class="select select-bordered select-sm"><option value="">Sem projeto</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
      <label class="focus-field"><span>Ciclos</span><input v-model="form.cycles" type="number" min="1" max="8" placeholder="padrão do tipo" /></label>
      <label class="focus-field"><span>Parar às</span><input v-model="form.deadline" type="time" /></label>
      <div class="focus-form-actions"><button class="panel-action primary-action" type="submit" :disabled="busy || !form.goal.trim()"><i class="fa-solid fa-play" /> Iniciar foco</button><small>Se os ciclos não couberem antes do limite, o Lumard diz quantos cabem e não inicia.</small></div>
    </form>
  </section>

  <section class="focus-panel">
    <header class="focus-panel-heading"><h2>Avisos</h2></header>
    <div class="focus-prefs">
      <label><input type="checkbox" :checked="preferences.notifyStart" @change="emit('preferences', { ...preferences, notifyStart: ($event.target as HTMLInputElement).checked })" /> Avisar ao iniciar</label>
      <label><input type="checkbox" :checked="preferences.notifyBreaks" @change="emit('preferences', { ...preferences, notifyBreaks: ($event.target as HTMLInputElement).checked })" /> Avisar fim de foco e de pausa</label>
      <small>Aviso de limite próximo e de encerramento sempre chegam. O texto nunca traz o objetivo.</small>
    </div>
  </section>

  <section class="focus-panel">
    <header class="focus-panel-heading"><h2>Sessões recentes</h2><span>{{ history.length }}</span></header>
    <ul v-if="history.length" class="focus-history">
      <li v-for="session in history" :key="session.id">
        <div><strong>{{ session.goal }}</strong><small>{{ day(session.startedAt) }} {{ clock(session.startedAt) }} · {{ focusStateLabels[session.state] }}<template v-if="session.outcome"> · {{ focusOutcomeLabels[session.outcome] }}</template><template v-if="projectNameOf(session.projectId)"> · {{ projectNameOf(session.projectId) }}</template></small></div>
        <p v-if="session.note">{{ session.note }}</p>
        <p v-if="session.nextStep"><i class="fa-solid fa-arrow-right" /> {{ session.nextStep }}</p>
      </li>
    </ul>
    <div v-else class="section-empty"><i class="fa-regular fa-clock" /><span>Nenhuma sessão ainda.</span></div>
  </section>
</template>
