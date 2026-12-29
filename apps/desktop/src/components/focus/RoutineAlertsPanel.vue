<script setup lang="ts">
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
const suggestions: Array<{ label: string; title: string; message: string; timeOfDay: string; weekdays: Weekday[] }> = [
  { label: "Acordar e treino", title: "Rotina", message: "Hora de acordar e preparar a academia.", timeOfDay: "06:15", weekdays: workdays },
  { label: "Encerrar o trabalho", title: "Rotina", message: "Expediente acabou. Faça a transição antes de qualquer trabalho paralelo.", timeOfDay: "18:00", weekdays: workdays },
  { label: "Projeto pessoal", title: "Rotina", message: "Hora do projeto pessoal: uma entrega por vez.", timeOfDay: "19:00", weekdays: ["seg", "ter", "qui"] },
  { label: "Desacelerar", title: "Rotina", message: "Desacelerar: escreva a nota de retomada e feche o trabalho.", timeOfDay: "22:00", weekdays: workdays },
  { label: "Ir dormir", title: "Rotina", message: "Cama agora. Sono protege a academia de amanhã.", timeOfDay: "22:30", weekdays: workdays }
];

const form = reactive({ title: "Rotina", message: "", timeOfDay: "22:00", weekdays: [...workdays] as Weekday[] });

function fill(suggestion: (typeof suggestions)[number]) {
  form.title = suggestion.title;
  form.message = suggestion.message;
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
    <header class="focus-panel-heading"><h2>Avisos da rotina</h2><span>{{ alerts.length }}</span></header>
    <ul v-if="alerts.length" class="routine-list">
      <li v-for="alert in alerts" :key="alert.id" :class="{ off: !alert.enabled }">
        <div class="routine-when"><strong>{{ alert.timeOfDay }}</strong><small>{{ describeDays(alert.weekdays) }}</small></div>
        <div class="routine-what"><strong>{{ alert.message }}</strong><small v-if="isSkippedToday(alert, new Date())">pulado hoje</small></div>
        <div class="routine-actions">
          <button class="panel-action" type="button" :disabled="busy" @click="emit('toggle', alert)">{{ alert.enabled ? "Desligar" : "Ligar" }}</button>
          <button class="panel-action" type="button" :disabled="busy || !alert.enabled" @click="emit('skip', alert.id, !isSkippedToday(alert, new Date()))">{{ isSkippedToday(alert, new Date()) ? "Voltar hoje" : "Pular hoje" }}</button>
          <button class="panel-action" type="button" :disabled="busy" :aria-label="`Excluir aviso das ${alert.timeOfDay}`" @click="emit('remove', alert.id)"><i class="icon-[lucide--trash-2]" /></button>
        </div>
      </li>
    </ul>
    <p v-else class="focus-next">Nenhum aviso ainda. Escolha uma sugestão abaixo, ajuste o horário e adicione.</p>

    <div class="routine-suggestions" role="group" aria-label="Sugestões">
      <button v-for="suggestion in suggestions" :key="suggestion.label" class="panel-action" type="button" @click="fill(suggestion)">{{ suggestion.label }} · {{ suggestion.timeOfDay }}</button>
    </div>

    <form class="focus-form" @submit.prevent="submit">
      <label class="focus-field wide"><span>Mensagem</span><input v-model="form.message" maxlength="300" placeholder="O que o Lumard deve dizer?" /></label>
      <label class="focus-field"><span>Horário</span><input v-model="form.timeOfDay" type="time" required /></label>
      <label class="focus-field"><span>Título</span><input v-model="form.title" maxlength="80" /></label>
      <div class="focus-field wide"><span>Dias</span>
        <div class="routine-days" role="group" aria-label="Dias da semana"><button v-for="day in weekdays" :key="day.key" type="button" :class="['routine-day', { selected: form.weekdays.includes(day.key) }]" :aria-pressed="form.weekdays.includes(day.key)" @click="toggleDay(day.key)">{{ day.label }}</button></div>
      </div>
      <div class="focus-form-actions"><button class="panel-action primary-action" type="submit" :disabled="busy || !form.message.trim() || !form.weekdays.length"><i class="icon-[lucide--plus]" /> Adicionar aviso</button><small>Chega só com o Lumard rodando, até 15 min depois do horário. Dia ruim? "Pular hoje" mantém a regra.</small></div>
    </form>
  </section>
</template>
