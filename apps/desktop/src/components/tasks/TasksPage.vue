<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
import Ele from "../mascot/Ele.vue";
import { computed } from "vue";
import type { Project, Task } from "@lumard/contracts";
import type { TaskBoardColumn } from "../../composables/useTasks.js";
import { pageError } from "../../lib/pageError.js";

const props = defineProps<{
  projects: Project[];
  taskForm: { title: string; details: string; priority: Task["priority"]; projectId: string };
  taskView: "list" | "board";
  taskSprintFilter: "all" | "current" | "backlog";
  taskBoardGroup: "status" | "priority";
  taskFilter: "open" | "completed" | "all";
  taskSearch: string;
  focusedTaskId: string | null;
  taskFilters: ReadonlyArray<{ value: "open" | "completed" | "all"; label: MessageKey }>;
  taskSprint: { label: string };
  visibleTasks: Task[];
  taskStats: { open: number; completed: number; high: number; sprint: number; projectCount: number; progress: number };
  taskBoardColumns: TaskBoardColumn[];
  taskSearchTerm: string;
  taskProjectName: (task: Task) => string;
  taskPriorityLabel: (priority: Task["priority"]) => string;
  sessionDate: (value: string) => string;
}>();

const emit = defineEmits<{
  "update:taskView": [value: "list" | "board"];
  "update:taskSprintFilter": [value: "all" | "current" | "backlog"];
  "update:taskBoardGroup": [value: "status" | "priority"];
  "update:taskFilter": [value: "open" | "completed" | "all"];
  "update:taskSearch": [value: string];
  create: [];
  toggle: [task: Task];
  delete: [task: Task];
}>();

const drafting = computed(() => Boolean(props.taskForm.title.trim() || props.taskForm.details.trim()));
</script>

<template>
  <p class="ledger"><span><b>{{ taskStats.open }}</b> {{ t("tasks.openLower") }}<template v-if="taskStats.high">{{ t("tasks.highCount", { count: taskStats.high }) }}</template></span><span><b>{{ taskStats.completed }}</b> {{ taskStats.completed === 1 ? t("tasks.completedOne") : t("tasks.completedMany") }}</span><span><b>{{ taskStats.sprint }}</b> {{ t("tasks.inSprint", { range: taskSprint.label }) }}</span><span><b>{{ taskStats.projectCount }}</b> {{ taskStats.projectCount === 1 ? t("tasks.projectOne") : t("tasks.projectMany") }}</span></p>
  <section class="task-capture">
    <form class="task-capture-form" @submit.prevent="emit('create')">
      <div class="task-capture-row"><input v-model="taskForm.title" required maxlength="180" :aria-label="t('tasks.titleLabel')" :placeholder="t('tasks.titlePlaceholder')" /><button class="panel-action primary-action" type="submit"><i class="icon-[lucide--plus]" /> {{ t("tasks.add") }}</button></div>
      <textarea v-if="drafting" v-model="taskForm.details" maxlength="4000" rows="2" :aria-label="t('tasks.detailsLabel')" :placeholder="t('tasks.detailsPlaceholder')" />
      <div v-if="drafting" class="task-capture-controls">
        <label><span>{{ t("common.priority") }}</span><select v-model="taskForm.priority" class="select" :aria-label="t('common.priority')"><option value="low">{{ t("tasks.low") }}</option><option value="normal">{{ t("tasks.normal") }}</option><option value="high">{{ t("tasks.high") }}</option></select></label>
        <label><span>{{ t("common.project") }}</span><select v-model="taskForm.projectId" class="select" :aria-label="t('common.project')"><option value="">{{ t("tasks.personal") }}</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
      </div>
    </form>
  </section>
  <p v-if="pageError" class="page-error">{{ pageError }}</p>
  <div class="task-toolbar">
    <div class="task-view-switch" role="tablist" :aria-label="t('tasks.viewLabel')">
      <button type="button" :class="{ active: taskView === 'list' }" role="tab" :aria-selected="taskView === 'list'" @click="emit('update:taskView', 'list')"><i class="icon-[lucide--list]" /> {{ t("tasks.listView") }}</button>
      <button type="button" :class="{ active: taskView === 'board' }" role="tab" :aria-selected="taskView === 'board'" @click="emit('update:taskView', 'board')"><i class="icon-[lucide--columns-2]" /> Board</button>
    </div>
    <div class="task-toolbar-divider" />
    <label class="task-toolbar-select"><span>Sprint</span>
      <select :value="taskSprintFilter" class="select" :aria-label="t('tasks.sprintLabel')" @change="emit('update:taskSprintFilter', ($event.target as HTMLSelectElement).value as 'all' | 'current' | 'backlog')">
        <option value="all">{{ t("tasks.allTasks") }}</option><option value="current">{{ t("tasks.currentSprint") }}</option><option value="backlog">Backlog</option>
      </select>
    </label>
    <label v-if="taskView === 'board'" class="task-toolbar-select"><span>{{ t("tasks.groupBy") }}</span>
      <select :value="taskBoardGroup" class="select" :aria-label="t('tasks.groupLabel')" @change="emit('update:taskBoardGroup', ($event.target as HTMLSelectElement).value as 'status' | 'priority')">
        <option value="status">Status</option><option value="priority">{{ t("common.priority") }}</option>
      </select>
    </label>
    <label class="task-search"><i class="icon-[lucide--search]" /><input :value="taskSearch" type="search" :aria-label="t('tasks.search')" :placeholder="t('tasks.search')" @input="emit('update:taskSearch', ($event.target as HTMLInputElement).value)" /><button v-if="taskSearch" type="button" :aria-label="t('tasks.clearSearchLabel')" :title="t('tasks.clearSearch')" @click="emit('update:taskSearch', '')"><i class="icon-[lucide--x]" /></button></label>
    <div class="segmented"><button v-for="filter in taskFilters" :key="filter.value" :class="{ selected: taskFilter === filter.value }" type="button" @click="emit('update:taskFilter', filter.value)">{{ t(filter.label) }}</button></div>
  </div>
  <div class="task-content-heading"><div><h2>{{ taskSprintFilter === 'current' ? t("tasks.currentSprint") : taskSprintFilter === 'backlog' ? 'Backlog' : t("tasks.allTasks") }}</h2></div><span>{{ visibleTasks.length }} {{ visibleTasks.length === 1 ? t("tasks.taskOne") : t("tasks.taskMany") }}</span></div>
  <div v-if="visibleTasks.length && taskView === 'list'" class="task-list task-list-human">
    <article v-for="task in visibleTasks" :key="task.id" :data-task-id="task.id" class="task-row" :class="{ completed: task.status === 'completed', 'search-highlight': focusedTaskId === task.id }">
      <button class="task-check" type="button" :aria-label="task.status === 'open' ? t('tasks.complete') : t('tasks.reopen')" @click="emit('toggle', task)"><i v-if="task.status === 'completed'" class="icon-[lucide--check]" /></button>
      <div class="task-copy"><strong>{{ task.title }}</strong><p v-if="task.details">{{ task.details }}</p><small><span class="task-meta-project"><i class="icon-[lucide--folder]" /> {{ taskProjectName(task) }}</span><span class="task-meta-priority" :class="task.priority"><i class="icon-[lucide--flag]" /> {{ taskPriorityLabel(task.priority) }}</span><span><i class="icon-[lucide--clock]" /> {{ sessionDate(task.updatedAt) }}</span></small></div>
      <button class="quiet-icon danger" type="button" :aria-label="t('tasks.removeNamed', { title: task.title })" @click="emit('delete', task)"><i class="icon-[lucide--trash-2]" /></button>
    </article>
  </div>
  <div v-else-if="visibleTasks.length && taskView === 'board'" :class="['task-board', 'task-board-personal', { 'task-board-priority': taskBoardGroup === 'priority' }]">
    <section v-for="column in taskBoardColumns" :key="column.key" class="task-board-column">
      <header><div><span class="task-column-icon" :class="column.tone"><i :class="[column.icon]" /></span><h3>{{ column.label }}</h3></div><span class="task-column-count">{{ column.tasks.length }}</span></header>
      <div class="task-board-cards">
        <article v-for="task in column.tasks" :key="task.id" :data-task-id="task.id" class="task-card" :class="{ completed: task.status === 'completed', 'search-highlight': focusedTaskId === task.id }">
          <div class="task-card-top"><button class="task-check" type="button" :aria-label="task.status === 'open' ? t('tasks.complete') : t('tasks.reopen')" @click="emit('toggle', task)"><i v-if="task.status === 'completed'" class="icon-[lucide--check]" /></button><span class="task-card-priority" :class="task.priority"><i class="icon-[lucide--flag]" /> {{ taskPriorityLabel(task.priority) }}</span><button class="task-card-delete" type="button" :aria-label="t('tasks.removeNamed', { title: task.title })" @click="emit('delete', task)"><i class="icon-[lucide--trash-2]" /></button></div>
          <strong>{{ task.title }}</strong>
          <p v-if="task.details">{{ task.details }}</p>
          <footer><span><i class="icon-[lucide--folder]" /> {{ taskProjectName(task) }}</span><time>{{ sessionDate(task.updatedAt) }}</time></footer>
        </article>
        <div v-if="!column.tasks.length" class="task-column-empty"><i class="icon-[lucide--sparkles]" /><span>{{ t("tasks.columnEmpty") }}</span></div>
      </div>
    </section>
  </div>
  <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" />
    <strong>{{ taskSearchTerm ? t("tasks.emptySearch") : taskSprintFilter === 'current' ? t("tasks.emptySprint") : taskSprintFilter === 'backlog' ? t("tasks.emptyBacklog") : t("tasks.emptyList") }}</strong>
    <span>{{ taskSearchTerm ? t("tasks.emptySearchHint") : t("tasks.emptyHint") }}</span>
    <button v-if="taskSprintFilter !== 'all'" class="panel-action" type="button" @click="emit('update:taskSprintFilter', 'all')">{{ t("tasks.seeAll") }}</button>
  </div>
</template>
