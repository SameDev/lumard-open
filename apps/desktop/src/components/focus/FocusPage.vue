<script setup lang="ts">
import { intlLocale, t } from "../../i18n/index.js";
import { computed, reactive, ref } from "vue";
import type { FinishFocusInput, FocusOutcome, FocusPreferences, FocusSession, Project, StartFocusInput } from "@lumard/contracts";
import { useVisibleTicker } from "../../composables/useVisibleTicker.js";
import TimeField from "../TimeField.vue";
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
const clock = (value: string) => new Date(value).toLocaleTimeString(intlLocale.value, { hour: "2-digit", minute: "2-digit" });
const day = (value: string) => new Date(value).toLocaleDateString(intlLocale.value, { day: "2-digit", month: "2-digit" });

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
  <div class="focus-hero"><div><p>{{ t("focus.intro") }}</p></div></div>

  <section v-if="current && (active || awaitingResult)" class="focus-panel focus-live" :class="`state-${current.state}`" aria-live="polite">
    <header class="focus-live-head">
      <span class="focus-state">{{ t(focusStateLabels[current.state]) }}</span>
      <span v-if="active">{{ t("focus.block", { cycle: current.cycle, total: current.cyclesTotal }) }}</span>
      <span v-if="projectNameOf(current.projectId)"><i class="icon-[lucide--folder]" /> {{ projectNameOf(current.projectId) }}</span>
      <span v-if="current.deadlineLocal"><i class="icon-[lucide--clock]" /> {{ t("focus.deadline", { time: current.deadlineLocal }) }}</span>
    </header>
    <h2 class="focus-goal">{{ current.goal }}</h2>
    <div v-if="left !== null" class="focus-clock" role="timer">{{ formatCountdown(left) }}</div>

    <div v-if="active" class="focus-actions">
      <button v-if="current.state !== 'paused'" class="panel-action" type="button" :disabled="busy" @click="emit('pause', current.id)"><i class="icon-[lucide--pause]" /> {{ t("focus.pause") }}</button>
      <button v-else class="panel-action primary-action" type="button" :disabled="busy" @click="emit('resume', current.id)"><i class="icon-[lucide--play]" /> {{ t("focus.resume") }}</button>
      <button class="panel-action" type="button" :disabled="busy" @click="endNow(current.id)"><i class="icon-[lucide--flag]" /> {{ t("focus.finish") }}</button>
      <button v-if="!confirmingCancel" class="panel-action" type="button" :disabled="busy" @click="confirmingCancel = true"><i class="icon-[lucide--x]" /> {{ t("common.cancel") }}</button>
      <button v-else class="panel-action" type="button" :disabled="busy" @click="emit('cancel', current.id); confirmingCancel = false"><i class="icon-[lucide--x]" /> {{ t("focus.cancelUnrecorded") }}</button>
    </div>

    <form v-else class="focus-result" @submit.prevent="submitResult(current.id)">
      <h3>{{ t("focus.howWasIt") }}</h3>
      <div class="focus-outcomes" role="radiogroup" :aria-label="t('focus.result')">
        <label v-for="outcome in outcomes" :key="outcome" :class="{ selected: result.outcome === outcome }"><input v-model="result.outcome" type="radio" name="focus-outcome" :value="outcome" />{{ t(focusOutcomeLabels[outcome]) }}</label>
      </div>
      <label class="focus-field"><span>{{ t("focus.note") }}</span><input v-model="result.note" maxlength="1000" :placeholder="t('focus.notePlaceholder')" /></label>
      <label class="focus-field"><span>{{ t("focus.nextStep") }}</span><input v-model="result.nextStep" maxlength="1000" :placeholder="t('focus.nextStepPlaceholder')" /></label>
      <button class="panel-action primary-action" type="submit" :disabled="busy"><i class="icon-[lucide--check]" /> {{ t("focus.record") }}</button>
    </form>
  </section>

  <section v-else class="focus-panel">
    <header class="focus-panel-heading"><h2>{{ t("focus.newBlock") }}</h2></header>
    <p v-if="nextStep" class="focus-next"><i class="icon-[lucide--arrow-right]" /> <strong>{{ t("focus.lastTime") }}</strong> {{ nextStep }}</p>
    <form class="focus-form" @submit.prevent="submitStart">
      <label class="focus-field wide"><span>{{ t("focus.goal") }}</span><input v-model="form.goal" required maxlength="240" :placeholder="t('focus.goalPlaceholder')" /></label>
      <label class="focus-field"><span>{{ t("focus.kind") }}</span><select v-model="form.preset" class="select"><option v-for="preset in presets.filter((item) => item !== 'custom')" :key="preset" :value="preset">{{ t(focusPresetLabels[preset]) }}</option></select></label>
      <label class="focus-field"><span>{{ t("common.project") }}</span><select v-model="form.projectId" class="select"><option value="">{{ t("common.noProject") }}</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
      <label class="focus-field"><span>{{ t("focus.cycles") }}</span><input v-model="form.cycles" type="number" min="1" max="8" :placeholder="t('focus.cyclesPlaceholder')" /></label>
      <label class="focus-field"><span>{{ t("focus.stopAt") }}</span><TimeField v-model="form.deadline" /></label>
      <div class="focus-form-actions"><button class="panel-action primary-action" type="submit" :disabled="busy || !form.goal.trim()"><i class="icon-[lucide--play]" /> {{ t("focus.start") }}</button><small>{{ t("focus.fitHint") }}</small></div>
    </form>
  </section>

  <section class="focus-panel">
    <header class="focus-panel-heading"><h2>{{ t("focus.alerts") }}</h2></header>
    <div class="focus-prefs">
      <label><input type="checkbox" :checked="preferences.notifyStart" @change="emit('preferences', { ...preferences, notifyStart: ($event.target as HTMLInputElement).checked })" /> {{ t("focus.alertStart") }}</label>
      <label><input type="checkbox" :checked="preferences.notifyBreaks" @change="emit('preferences', { ...preferences, notifyBreaks: ($event.target as HTMLInputElement).checked })" /> {{ t("focus.alertPhases") }}</label>
      <small>{{ t("focus.alertsHint") }}</small>
    </div>
  </section>

  <section class="focus-panel">
    <header class="focus-panel-heading"><h2>{{ t("focus.recent") }}</h2><span>{{ history.length }}</span></header>
    <ul v-if="history.length" class="focus-history">
      <li v-for="session in history" :key="session.id">
        <div><strong>{{ session.goal }}</strong><small>{{ day(session.startedAt) }} {{ clock(session.startedAt) }} · {{ t(focusStateLabels[session.state]) }}<template v-if="session.outcome"> · {{ t(focusOutcomeLabels[session.outcome]) }}</template><template v-if="projectNameOf(session.projectId)"> · {{ projectNameOf(session.projectId) }}</template></small></div>
        <p v-if="session.note">{{ session.note }}</p>
        <p v-if="session.nextStep"><i class="icon-[lucide--arrow-right]" /> {{ session.nextStep }}</p>
      </li>
    </ul>
    <div v-else class="section-empty"><i class="icon-[lucide--clock]" /><span>{{ t("focus.noSessions") }}</span></div>
  </section>
</template>
