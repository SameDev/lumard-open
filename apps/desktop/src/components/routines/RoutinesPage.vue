<script setup lang="ts">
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

const eventTriggerLabels: Record<RoutineEventTrigger, string> = {
  "tool.failed": "Quando uma ferramenta falhar",
  "system.notification": "Quando houver uma notificação do sistema",
  "project.changed": "Quando o projeto ativo mudar",
  "project.file_changed": "Quando houver mudanças não commitadas num projeto",
  "project.commit_created": "Quando um novo commit for feito num projeto",
  "terminal.opened": "Quando um terminal for aberto",
  "ollama.pull.failed": "Quando o download de um modelo Ollama falhar",
  "ollama.model.deleted": "Quando um modelo Ollama for removido"
};
const eventTriggerOptions = Object.entries(eventTriggerLabels) as [RoutineEventTrigger, string][];

function onScheduleChange(routine: Routine, event: Event) {
  emit("set-schedule", routine, (event.target as HTMLInputElement).value);
}

function onEventTriggerChange(routine: Routine, event: Event) {
  emit("set-event-trigger", routine, (event.target as HTMLSelectElement).value);
}

function eventTriggerLabel(trigger: string | null): string {
  return trigger ? eventTriggerLabels[trigger as RoutineEventTrigger] ?? trigger : "";
}
</script>

<template>
  <form class="workspace-form routine-form" @submit.prevent="emit('save')">
    <input v-model="routineForm.name" required maxlength="100" aria-label="Nome da rotina" placeholder="Nova rotina, como Briefing da manhã" />
    <template v-if="drafting">
      <textarea v-model="routineForm.prompt" required maxlength="8000" rows="4" aria-label="Instruções da rotina" placeholder="O que o Lumard deve fazer quando esta rotina rodar?" />
      <div class="routine-schedule">
        <label class="routine-schedule-field"><span>Horário diário (opcional)</span><TimeField v-model="routineForm.dailyAt" /></label>
        <label class="routine-schedule-field"><span>Ou rodar quando (opcional)</span>
          <select v-model="routineForm.eventTrigger">
            <option value="">Nenhum evento</option>
            <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
      </div>
      <p class="quiet">Com horário ou evento, a rotina roda sozinha e avisa se achar que vale a pena. Sem nenhum dos dois, ela espera você clicar em Preparar conversa.</p>
      <button class="panel-action primary-action" type="submit"><i class="icon-[lucide--plus]" /> Guardar rotina</button>
    </template>
  </form>
  <p v-if="pageError" class="page-error">{{ pageError }}</p>
  <div v-if="routines.length" class="routine-list">
    <article v-for="routine in routines" :key="routine.id" class="routine-card">
      <div>
        <h2>{{ routine.name }}</h2>
        <p>{{ routine.prompt }}</p>
        <small v-if="routine.lastRunAt" class="routine-last-run">Última execução automática: {{ new Date(routine.lastRunAt).toLocaleString('pt-BR') }}</small>
        <small v-if="routine.eventTrigger" class="routine-last-run">Dispara: {{ eventTriggerLabel(routine.eventTrigger) }}</small>
      </div>
      <div class="routine-actions">
        <label class="routine-schedule-field"><span>Rodar sozinha às</span><TimeField :model-value="routine.dailyAt ?? ''" @change="onScheduleChange(routine, $event)" /></label>
        <label class="routine-schedule-field"><span>Ou rodar quando</span>
          <select :value="routine.eventTrigger ?? ''" @change="onEventTriggerChange(routine, $event)">
            <option value="">Nenhum evento</option>
            <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
        <span v-if="routine.dailyAt || routine.eventTrigger" class="routine-toggle"><span>Ativa</span><button type="button" :class="['toggle-control', { on: routine.enabled }]" :aria-pressed="routine.enabled" :aria-label="`${routine.enabled ? 'Desativar' : 'Ativar'} execução automática de ${routine.name}`" @click="emit('toggle-enabled', routine)"><span /></button></span>
        <button class="panel-action primary-action" type="button" @click="emit('use', routine)"><i class="icon-[lucide--play]" /> Preparar conversa</button>
        <button class="quiet-icon danger" type="button" :aria-label="`Apagar ${routine.name}`" @click="emit('delete', routine)"><i class="icon-[lucide--trash-2]" /></button>
      </div>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" /><strong>Nenhuma rotina guardada</strong><span>Crie checklists ou prompts que você repete com frequência. Com horário, eles rodam sozinhos.</span></div>
</template>
