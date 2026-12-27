<script setup lang="ts">
import EnaMask from "../voice/EnaMask.vue";
import type { Routine, RoutineEventTrigger } from "@lumard/contracts";
import { pageError } from "../../lib/pageError.js";

defineProps<{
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
  <div class="section-heading"><h1><i class="fa-solid fa-arrows-rotate h-icon" aria-hidden="true" />Rotinas</h1><p>Guarde instruções reutilizáveis. "Preparar conversa" deixa pronta pra você revisar e enviar. Dê um horário diário ou um evento pra rotina rodar sozinha — se ela decidir que vale a pena, te avisa direto.</p></div>
  <form class="workspace-form routine-form" @submit.prevent="emit('save')">
    <input v-model="routineForm.name" required maxlength="100" placeholder="Nome da rotina — ex.: Briefing matinã" />
    <textarea v-model="routineForm.prompt" required maxlength="8000" rows="4" placeholder="O que o Lumard deve fazer quando esta rotina rodar?" />
    <label class="routine-schedule-field"><span>Horário diário (opcional)</span><input v-model="routineForm.dailyAt" type="time" /></label>
    <label class="routine-schedule-field"><span>Ou rodar quando (opcional)</span>
      <select v-model="routineForm.eventTrigger">
        <option value="">Nenhum evento</option>
        <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ label }}</option>
      </select>
    </label>
    <button class="panel-action primary-action" type="submit"><i class="fa-solid fa-plus" /> Guardar rotina</button>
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
        <label class="routine-schedule-field"><span>Rodar sozinha às</span><input type="time" :value="routine.dailyAt ?? ''" @change="onScheduleChange(routine, $event)" /></label>
        <label class="routine-schedule-field"><span>Ou rodar quando</span>
          <select :value="routine.eventTrigger ?? ''" @change="onEventTriggerChange(routine, $event)">
            <option value="">Nenhum evento</option>
            <option v-for="[value, label] in eventTriggerOptions" :key="value" :value="value">{{ label }}</option>
          </select>
        </label>
        <span v-if="routine.dailyAt || routine.eventTrigger" class="routine-toggle"><span>Ativa</span><button type="button" :class="['toggle-control', { on: routine.enabled }]" :aria-pressed="routine.enabled" :aria-label="`${routine.enabled ? 'Desativar' : 'Ativar'} execução automática de ${routine.name}`" @click="emit('toggle-enabled', routine)"><span /></button></span>
        <button class="panel-action primary-action" type="button" @click="emit('use', routine)"><i class="fa-solid fa-play" /> Preparar conversa</button>
        <button class="quiet-icon danger" type="button" :aria-label="`Apagar ${routine.name}`" @click="emit('delete', routine)"><i class="fa-solid fa-trash" /></button>
      </div>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><EnaMask stage="curious" :size="56" /><strong>Nenhuma rotina guardada</strong><span>Crie checklists ou prompts que você repete com frequência — com horário, eles rodam sozinhos.</span></div>
</template>
