<script setup lang="ts">
import type { Task } from "@lumard/contracts";

defineProps<{
  weekLabel: string;
  reviewStats: { created: number; completed: number; open: number; high: number; projects: number };
  completedTasks: Task[];
  attentionTasks: Task[];
  taskProjectName: (task: Task) => string;
  sessionDate: (value: string) => string;
}>();

const emit = defineEmits<{ "open-tasks": [] }>();
const shown = (listed: number, total: number) => (listed < total ? `${listed} de ${total}` : String(listed));
</script>

<template>
  <div class="review-hero">
    <p class="ledger"><span><b>{{ reviewStats.completed }}</b> {{ reviewStats.completed === 1 ? 'concluída' : 'concluídas' }} de {{ weekLabel }}</span><span><b>{{ reviewStats.created }}</b> {{ reviewStats.created === 1 ? 'criada' : 'criadas' }}</span><span><b>{{ reviewStats.open }}</b> em aberto<template v-if="reviewStats.high"> ({{ reviewStats.high }} de prioridade alta)</template></span></p>
    <button class="panel-action" type="button" @click="emit('open-tasks')"><i class="icon-[lucide--list-checks]" /> Ver tarefas</button>
  </div>

  <div class="review-columns">
    <section class="review-panel"><header class="review-panel-heading"><div><h2>O que saiu do caminho</h2></div><span>{{ shown(completedTasks.length, reviewStats.completed) }}</span></header><div v-if="completedTasks.length" class="review-list"><div v-for="task in completedTasks" :key="task.id" class="review-row"><i class="icon-[lucide--circle-check]" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ sessionDate(task.updatedAt) }}</small></div></div></div><div v-else class="review-empty"><i class="icon-[lucide--flag]" /><span>Nenhuma tarefa concluída nesta semana ainda.</span></div></section>
    <section class="review-panel"><header class="review-panel-heading"><div><h2>O que ficou em aberto</h2></div><span>{{ shown(attentionTasks.length, reviewStats.open) }}</span></header><div v-if="attentionTasks.length" class="review-list"><div v-for="task in attentionTasks" :key="task.id" class="review-row"><i class="icon-[lucide--circle]" :class="task.priority" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ task.priority === 'high' ? 'prioridade alta' : 'em aberto' }}</small></div></div></div><div v-else class="review-empty"><i class="icon-[lucide--sparkles]" /><span>A fila de tarefas está sob controle.</span></div></section>
  </div>
</template>
