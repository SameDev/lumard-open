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
</script>

<template>
  <div class="review-hero"><div><h1><i class="fa-solid fa-clipboard-check h-icon" aria-hidden="true" />Revisão semanal</h1><p>{{ weekLabel }} · olhe para o que avançou e escolha onde colocar energia agora.</p></div><div class="review-hero-actions"><button class="panel-action" type="button" @click="emit('open-tasks')"><i class="fa-solid fa-list-check" /> Ver tarefas</button></div></div>

  <p class="ledger"><span><b>{{ reviewStats.completed }}</b> concluídas na semana</span><span><b>{{ reviewStats.created }}</b> capturadas</span><span><b>{{ reviewStats.open }}</b> em aberto<template v-if="reviewStats.high"> ({{ reviewStats.high }} de prioridade alta)</template></span></p>

  <div class="review-columns">
    <section class="review-panel"><header class="review-panel-heading"><div><h2><i class="fa-solid fa-flag-checkered h-icon" aria-hidden="true" />O que saiu do caminho</h2></div><span>{{ completedTasks.length }}</span></header><div v-if="completedTasks.length" class="review-list"><div v-for="task in completedTasks" :key="task.id" class="review-row"><i class="fa-solid fa-circle-check" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ sessionDate(task.updatedAt) }}</small></div></div></div><div v-else class="review-empty"><i class="fa-solid fa-flag-checkered" /><span>Nenhuma tarefa concluída nesta semana ainda.</span></div></section>
    <section class="review-panel"><header class="review-panel-heading"><div><h2><i class="fa-solid fa-scale-balanced h-icon" aria-hidden="true" />O que precisa de decisão</h2></div><span>{{ attentionTasks.length }}</span></header><div v-if="attentionTasks.length" class="review-list"><div v-for="task in attentionTasks" :key="task.id" class="review-row"><i class="fa-solid fa-circle" :class="task.priority" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ task.priority === 'high' ? 'prioridade alta' : 'em aberto' }}</small></div></div></div><div v-else class="review-empty"><i class="fa-solid fa-sparkles" /><span>A fila de tarefas está sob controle.</span></div></section>
  </div>
</template>
