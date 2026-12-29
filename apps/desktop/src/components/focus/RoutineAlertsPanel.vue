<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
import { reactive } from "vue";
import type { RoutineAlert, RoutineAlertInput, Weekday } from "@lumard/contracts";
import { describeDays, isSkippedToday, padTime, weekdays } from "../../lib/routineAlerts.js";

defineProps<{ alerts: RoutineAlert[]; busy: boolean }>();

const emit = defineEmits<{
  create: [input: RoutineAlertInput];
  toggle: [alert: RoutineAlert];
  skip: [id: string, skip: boolean];
  remove: [id: string];
}>();

const workdays: Weekday[] = ["seg", "ter", "qua", "qui", "sex"];
const suggestions: Array<{ label: MessageKey; title: MessageKey; message: MessageKey; timeOfDay: string; weekdays: Weekday[] }> = [
  { label: "routineAlerts.wakeLabel", title: "routineAlerts.defaultTitle", message: "routineAlerts.wakeMessage", timeOfDay: "06:15", weekdays: workdays },
  { label: "routineAlerts.endWorkLabel", title: "routineAlerts.defaultTitle", message: "routineAlerts.endWorkMessage", timeOfDay: "18:00", weekdays: workdays },
  { label: "routineAlerts.sideLabel", title: "routineAlerts.defaultTitle", message: "routineAlerts.sideMessage", timeOfDay: "19:00", weekdays: ["seg", "ter", "qui"] },
  { label: "routineAlerts.slowLabel", title: "routineAlerts.defaultTitle", message: "routineAlerts.slowMessage", timeOfDay: "22:00", weekdays: workdays },
  { label: "routineAlerts.sleepLabel", title: "routineAlerts.defaultTitle", message: "routineAlerts.sleepMessage", timeOfDay: "22:30", weekdays: workdays }
];

const form = reactive({ title: t("routineAlerts.defaultTitle"), message: "", timeOfDay: "22:00", weekdays: [...workdays] as Weekday[] });

function fill(suggestion: (typeof suggestions)[number]) {
  form.title = t(suggestion.title);
  form.message = t(suggestion.message);
  form.timeOfDay = suggestion.timeOfDay;
  form.weekdays = [...suggestion.weekdays];
}

function toggleDay(day: Weekday) {
  form.weekdays = form.weekdays.includes(day) ? form.weekdays.filter((item) => item !== day) : [...form.weekdays, day];
}

function submit() {
  if (!form.message.trim() || !form.title.trim() || !form.weekdays.length || !form.timeOfDay) return;
  emit("create", { title: form.title.trim(), message: form.message.trim(), timeOfDay: padTime(form.timeOfDay), weekdays: [...form.weekdays], enabled: true });
  form.message = "";
}
</script>

<template>
  <section class="focus-panel">
    <header class="focus-panel-heading"><h2>{{ t("routineAlerts.title") }}</h2><span>{{ alerts.length }}</span></header>
    <ul v-if="alerts.length" class="routine-list">
      <li v-for="alert in alerts" :key="alert.id" :class="{ off: !alert.enabled }">
        <div class="routine-when"><strong>{{ alert.timeOfDay }}</strong><small>{{ describeDays(alert.weekdays) }}</small></div>
        <div class="routine-what"><strong>{{ alert.message }}</strong><small v-if="isSkippedToday(alert, new Date())">{{ t("routineAlerts.skippedToday") }}</small></div>
        <div class="routine-actions">
          <button class="panel-action" type="button" :disabled="busy" @click="emit('toggle', alert)">{{ alert.enabled ? t("common.turnOff") : t("common.turnOn") }}</button>
          <button class="panel-action" type="button" :disabled="busy || !alert.enabled" @click="emit('skip', alert.id, !isSkippedToday(alert, new Date()))">{{ isSkippedToday(alert, new Date()) ? t("routineAlerts.resumeToday") : t("routineAlerts.skipToday") }}</button>
          <button class="panel-action" type="button" :disabled="busy" :aria-label="t('routineAlerts.deleteLabel', { time: alert.timeOfDay })" @click="emit('remove', alert.id)"><i class="icon-[lucide--trash-2]" /></button>
        </div>
      </li>
    </ul>
    <p v-else class="focus-next">{{ t("routineAlerts.empty") }}</p>

    <div class="routine-suggestions" role="group" :aria-label="t('routineAlerts.suggestions')">
      <button v-for="suggestion in suggestions" :key="suggestion.label" class="panel-action" type="button" @click="fill(suggestion)">{{ t(suggestion.label) }} · {{ suggestion.timeOfDay }}</button>
    </div>

    <form class="focus-form" @submit.prevent="submit">
      <label class="focus-field wide"><span>{{ t("routineAlerts.message") }}</span><input v-model="form.message" maxlength="300" :placeholder="t('routineAlerts.messagePlaceholder')" /></label>
      <label class="focus-field"><span>{{ t("routineAlerts.time") }}</span><input v-model="form.timeOfDay" type="time" required /></label>
      <label class="focus-field"><span>{{ t("routineAlerts.titleField") }}</span><input v-model="form.title" maxlength="80" /></label>
      <div class="focus-field wide"><span>{{ t("routineAlerts.days") }}</span>
        <div class="routine-days" role="group" :aria-label="t('routineAlerts.weekdays')"><button v-for="day in weekdays" :key="day.key" type="button" :class="['routine-day', { selected: form.weekdays.includes(day.key) }]" :aria-pressed="form.weekdays.includes(day.key)" @click="toggleDay(day.key)">{{ t(day.label) }}</button></div>
      </div>
      <div class="focus-form-actions"><button class="panel-action primary-action" type="submit" :disabled="busy || !form.message.trim() || !form.weekdays.length"><i class="icon-[lucide--plus]" /> {{ t("routineAlerts.add") }}</button><small>{{ t("routineAlerts.hint") }}</small></div>
    </form>
  </section>
</template>
