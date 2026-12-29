<script setup lang="ts">
import { intlLocale, t, type MessageKey } from "../../i18n/index.js";
import { computed } from "vue";
import Ele from "../mascot/Ele.vue";
import type { Routine, RoutineEventTrigger } from "@lumard/contracts";
import { pageError } from "../../lib/pageError.js";
import TimeField from "../TimeField.vue";

const props = defineProps<{
  routines: Routine[];
  routineForm: { name: string; prompt: string; dailyAt: string; eventTrigger: string };
}>();

const emit = defineEmits<{
  save: [];
  use: [routine: Routine];
  delete: [routine: Routine];
  "toggle-enabled": [routine: Routine];
  "set-schedule": [routine: Routine, dailyAt: string];
  "set-event-trigger": [routine: Routine, eventTrigger: string];
}>();

const drafting = computed(() => Boolean(props.routineForm.name.trim() || props.routineForm.prompt.trim()));

const eventTriggerLabels: Record<RoutineEventTrigger, MessageKey> = {
  "tool.failed": "routines.onToolFailed",
  "system.notification": "routines.onNotification",
  "project.changed": "routines.onProjectChanged",
  "project.file_changed": "routines.onFileChanged",
  "project.commit_created": "routines.onCommit",
  "terminal.opened": "routines.onTerminal",
  "ollama.pull.failed": "routines.onPullFailed",
  "ollama.model.deleted": "routines.onModelDeleted"
};
const eventTriggerOptions = Object.entries(eventTriggerLabels) as [RoutineEventTrigger, MessageKey][];

function onScheduleChange(routine: Routine, event: Event) {
  emit("set-schedule", routine, (event.target as HTMLInputElement).value);
}

function onEventTriggerChange(routine: Routine, event: Event) {
  emit("set-event-trigger", routine, (event.target as HTMLSelectElement).value);
}

function eventTriggerLabel(trigger: string | null): string {
  const known = eventTriggerOptions.find(([value]) => value === trigger);
  return known ? t(known[1]) : trigger ?? "";
}
</script>

<template>
  <form class="workspace-form routine-form" @submit.prevent="emit('save')">
    <input v-model="routineForm.name" required maxlength="100" :aria-label="t('routines.nameLabel')" :placeholder="t('routines.namePlaceholder')" />
    <template v-if="drafting">
      <textarea v-model="routineForm.prompt" required maxlength="8000" rows="4" :aria-label="t('routines.promptLabel')" :placeholder="t('routines.promptPlaceholder')" />
      <div class="routine-schedule">
        <label class="routine-schedule-field"><span>{{ t("routines.dailyTime") }}</span><TimeField v-model="routineForm.dailyAt" /></label>
        <label class="routine-schedule-field"><span>{{ t("routines.orRunWhenOptional") }}</span>
          <select v-model="routineForm.eventTrigger">
            <option value="">{{ t("routines.noEvent") }}</option>
            <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ t(label) }}</option>
          </select>
        </label>
      </div>
      <p class="quiet">{{ t("routines.hint") }}</p>
      <button class="panel-action primary-action" type="submit"><i class="icon-[lucide--plus]" /> {{ t("routines.save") }}</button>
    </template>
  </form>
  <p v-if="pageError" class="page-error">{{ pageError }}</p>
  <div v-if="routines.length" class="routine-list">
    <article v-for="routine in routines" :key="routine.id" class="routine-card">
      <div>
        <h2>{{ routine.name }}</h2>
        <p>{{ routine.prompt }}</p>
        <small v-if="routine.lastRunAt" class="routine-last-run">{{ t("routines.lastRun", { date: new Date(routine.lastRunAt).toLocaleString(intlLocale) }) }}</small>
        <small v-if="routine.eventTrigger" class="routine-last-run">{{ t("routines.trigger", { event: eventTriggerLabel(routine.eventTrigger) }) }}</small>
      </div>
      <div class="routine-actions">
        <label class="routine-schedule-field"><span>{{ t("routines.runAt") }}</span><TimeField :model-value="routine.dailyAt ?? ''" @change="onScheduleChange(routine, $event)" /></label>
        <label class="routine-schedule-field"><span>{{ t("routines.orRunWhen") }}</span>
          <select :value="routine.eventTrigger ?? ''" @change="onEventTriggerChange(routine, $event)">
            <option value="">{{ t("routines.noEvent") }}</option>
            <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ t(label) }}</option>
          </select>
        </label>
        <span v-if="routine.dailyAt || routine.eventTrigger" class="routine-toggle"><span>{{ t("routines.active") }}</span><button type="button" :class="['toggle-control', { on: routine.enabled }]" :aria-pressed="routine.enabled" :aria-label="t('routines.toggleLabel', { action: routine.enabled ? t('routines.disable') : t('routines.enable'), name: routine.name })" @click="emit('toggle-enabled', routine)"><span /></button></span>
        <button class="panel-action primary-action" type="button" @click="emit('use', routine)"><i class="icon-[lucide--play]" /> {{ t("routines.prepare") }}</button>
        <button class="quiet-icon danger" type="button" :aria-label="t('routines.deleteNamed', { name: routine.name })" @click="emit('delete', routine)"><i class="icon-[lucide--trash-2]" /></button>
      </div>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" /><strong>{{ t("routines.empty") }}</strong><span>{{ t("routines.emptyHint") }}</span></div>
</template>
