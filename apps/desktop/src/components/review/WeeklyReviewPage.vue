<script setup lang="ts">
import { t } from "../../i18n/index.js";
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
const shown = (listed: number, total: number) => (listed < total ? t("review.listedOf", { listed, total }) : String(listed));
</script>

<template>
  <div class="review-hero">
    <p class="ledger"><span><b>{{ reviewStats.completed }}</b> {{ t("review.completedOf", { label: reviewStats.completed === 1 ? t("tasks.completedOne") : t("tasks.completedMany"), range: weekLabel }) }}</span><span><b>{{ reviewStats.created }}</b> {{ reviewStats.created === 1 ? t("review.createdOne") : t("review.createdMany") }}</span><span><b>{{ reviewStats.open }}</b> {{ t("tasks.openLower") }}<template v-if="reviewStats.high">{{ t("tasks.highCount", { count: reviewStats.high }) }}</template></span></p>
    <button class="panel-action" type="button" @click="emit('open-tasks')"><i class="icon-[lucide--list-checks]" /> {{ t("review.seeTasks") }}</button>
  </div>

  <div class="review-columns">
    <section class="review-panel"><header class="review-panel-heading"><div><h2>{{ t("review.outOfTheWay") }}</h2></div><span>{{ shown(completedTasks.length, reviewStats.completed) }}</span></header><div v-if="completedTasks.length" class="review-list"><div v-for="task in completedTasks" :key="task.id" class="review-row"><i class="icon-[lucide--circle-check]" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ sessionDate(task.updatedAt) }}</small></div></div></div><div v-else class="review-empty"><i class="icon-[lucide--flag]" /><span>{{ t("review.noneCompleted") }}</span></div></section>
    <section class="review-panel"><header class="review-panel-heading"><div><h2>{{ t("review.leftOpen") }}</h2></div><span>{{ shown(attentionTasks.length, reviewStats.open) }}</span></header><div v-if="attentionTasks.length" class="review-list"><div v-for="task in attentionTasks" :key="task.id" class="review-row"><i class="icon-[lucide--circle]" :class="task.priority" /><div><strong>{{ task.title }}</strong><small>{{ taskProjectName(task) }} · {{ task.priority === 'high' ? t("review.highPriority") : t("tasks.openLower") }}</small></div></div></div><div v-else class="review-empty"><i class="icon-[lucide--sparkles]" /><span>{{ t("review.underControl") }}</span></div></section>
  </div>
</template>
