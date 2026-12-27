<script setup lang="ts">
import EnaMask from "../voice/EnaMask.vue";
import { ref } from "vue";
import type { Project, Task } from "@lumard/contracts";
import type { TaskBoardColumn } from "../../composables/useTasks.js";
import { pageError } from "../../lib/pageError.js";

defineProps<{
  projects: Project[];
  taskForm: { title: string; details: string; priority: Task["priority"]; projectId: string };
  taskView: "list" | "board";
  taskSprintFilter: "all" | "current" | "backlog";
  taskBoardGroup: "status" | "priority";
  taskFilter: "open" | "completed" | "all";
  taskSearch: string;
  focusedTaskId: string | null;
  taskFilters: ReadonlyArray<{ value: "open" | "completed" | "all"; label: string }>;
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

const taskTitleInput = ref<HTMLInputElement | null>(null);
function focusTaskCapture() {
  taskTitleInput.value?.focus();
}
</script>

<template>
  <div class="task-hero">
    <div><h1><i class="fa-solid fa-list-check h-icon" aria-hidden="true" />Meu trabalho</h1><p>Organize o que importa, escolha a próxima ação e avance sem perder o fio.</p></div>
    <button class="panel-action primary-action" type="button" @click="focusTaskCapture"><i class="fa-solid fa-plus" /> Capturar tarefa</button>
  </div>
  <p class="ledger"><span><b>{{ taskStats.open }}</b> em aberto<template v-if="taskStats.high"> ({{ taskStats.high }} de prioridade alta)</template></span><span><b>{{ taskStats.completed }}</b> concluídas</span><span><b>{{ taskStats.sprint }}</b> na sprint atual · {{ taskSprint.label }}</span><span><b>{{ taskStats.projectCount }}</b> {{ taskStats.projectCount === 1 ? 'projeto' : 'projetos' }}</span></p>
  <section class="task-capture">
    <div class="task-capture-heading"><div><h2><i class="fa-solid fa-trophy h-icon" aria-hidden="true" />Qual é a próxima pequena vitória?</h2></div><span class="task-capture-hint">Enter para salvar</span></div>
    <form class="task-capture-form" @submit.prevent="emit('create')">
      <div class="task-capture-row"><input ref="taskTitleInput" v-model="taskForm.title" required maxlength="180" placeholder="Ex.: revisar proposta do cliente" /><button class="panel-action primary-action" type="submit"><i class="fa-solid fa-plus" /> Adicionar</button></div>
      <textarea v-model="taskForm.details" maxlength="4000" rows="2" placeholder="Contexto, próximo passo ou uma nota rápida (opcional)" />
      <div class="task-capture-controls">
        <label><span>Prioridade</span><select v-model="taskForm.priority" class="select select-bordered select-sm" aria-label="Prioridade"><option value="low">Baixa</option><option value="normal">Normal</option><option value="high">Alta</option></select></label>
        <label><span>Projeto</span><select v-model="taskForm.projectId" class="select select-bordered select-sm" aria-label="Projeto"><option value="">Pessoal</option><option v-for="project in projects" :key="project.id" :value="project.id">{{ project.name }}</option></select></label>
      </div>
    </form>
  </section>
  <p v-if="pageError" class="page-error">{{ pageError }}</p>
  <div class="task-toolbar">
    <div class="task-view-switch" role="tablist" aria-label="Visualização das tarefas">
      <button type="button" :class="{ active: taskView === 'list' }" role="tab" :aria-selected="taskView === 'list'" @click="emit('update:taskView', 'list')"><i class="fa-solid fa-list" /> Lista</button>
      <button type="button" :class="{ active: taskView === 'board' }" role="tab" :aria-selected="taskView === 'board'" @click="emit('update:taskView', 'board')"><i class="fa-solid fa-table-columns" /> Board</button>
    </div>
    <div class="task-toolbar-divider" />
    <label class="task-toolbar-select"><span>Sprint</span>
      <select :value="taskSprintFilter" class="select select-bordered select-sm" aria-label="Filtrar sprint" @change="emit('update:taskSprintFilter', ($event.target as HTMLSelectElement).value as 'all' | 'current' | 'backlog')">
        <option value="all">Todas as tarefas</option><option value="current">Sprint atual</option><option value="backlog">Backlog</option>
      </select>
    </label>
    <label v-if="taskView === 'board'" class="task-toolbar-select"><span>Agrupar</span>
      <select :value="taskBoardGroup" class="select select-bordered select-sm" aria-label="Agrupar board" @change="emit('update:taskBoardGroup', ($event.target as HTMLSelectElement).value as 'status' | 'priority')">
        <option value="status">Status</option><option value="priority">Prioridade</option>
      </select>
    </label>
    <label class="task-search"><i class="fa-solid fa-magnifying-glass" /><input :value="taskSearch" type="search" aria-label="Buscar tarefas" placeholder="Buscar tarefas" @input="emit('update:taskSearch', ($event.target as HTMLInputElement).value)" /><button v-if="taskSearch" type="button" aria-label="Limpar busca de tarefas" title="Limpar busca" @click="emit('update:taskSearch', '')"><i class="fa-solid fa-xmark" /></button></label>
    <div class="segmented"><button v-for="filter in taskFilters" :key="filter.value" :class="{ selected: taskFilter === filter.value }" type="button" @click="emit('update:taskFilter', filter.value)">{{ filter.label }}</button></div>
  </div>
  <div class="task-content-heading"><div><h2>{{ taskSprintFilter === 'current' ? 'Sprint atual' : taskSprintFilter === 'backlog' ? 'Backlog' : 'Todas as tarefas' }}</h2></div><span>{{ visibleTasks.length }} {{ visibleTasks.length === 1 ? 'tarefa' : 'tarefas' }}</span></div>
  <div v-if="visibleTasks.length && taskView === 'list'" class="task-list task-list-human">
    <article v-for="task in visibleTasks" :key="task.id" :data-task-id="task.id" class="task-row" :class="{ completed: task.status === 'completed', 'search-highlight': focusedTaskId === task.id }">
      <button class="task-check" type="button" :aria-label="task.status === 'open' ? 'Concluir tarefa' : 'Reabrir tarefa'" @click="emit('toggle', task)"><i :class="['fa-solid', task.status === 'completed' ? 'fa-check' : 'fa-circle']" /></button>
      <div class="task-copy"><strong>{{ task.title }}</strong><p v-if="task.details">{{ task.details }}</p><small><span class="task-meta-project"><i class="fa-solid fa-folder" /> {{ taskProjectName(task) }}</span><span class="task-meta-priority" :class="task.priority"><i class="fa-solid fa-flag" /> {{ taskPriorityLabel(task.priority) }}</span><span><i class="fa-regular fa-clock" /> {{ sessionDate(task.updatedAt) }}</span></small></div>
      <button class="quiet-icon danger" type="button" :aria-label="`Remover ${task.title}`" @click="emit('delete', task)"><i class="fa-solid fa-trash" /></button>
    </article>
  </div>
  <div v-else-if="visibleTasks.length && taskView === 'board'" :class="['task-board', 'task-board-personal', { 'task-board-priority': taskBoardGroup === 'priority' }]">
    <section v-for="column in taskBoardColumns" :key="column.key" class="task-board-column">
      <header><div><span class="task-column-icon" :class="column.tone"><i :class="['fa-solid', column.icon]" /></span><h3>{{ column.label }}</h3></div><span class="task-column-count">{{ column.tasks.length }}</span></header>
      <div class="task-board-cards">
        <article v-for="task in column.tasks" :key="task.id" :data-task-id="task.id" class="task-card" :class="{ completed: task.status === 'completed', 'search-highlight': focusedTaskId === task.id }">
          <div class="task-card-top"><button class="task-check" type="button" :aria-label="task.status === 'open' ? 'Concluir tarefa' : 'Reabrir tarefa'" @click="emit('toggle', task)"><i :class="['fa-solid', task.status === 'completed' ? 'fa-check' : 'fa-circle']" /></button><span class="task-card-priority" :class="task.priority"><i class="fa-solid fa-flag" /> {{ taskPriorityLabel(task.priority) }}</span><button class="task-card-delete" type="button" :aria-label="`Remover ${task.title}`" @click="emit('delete', task)"><i class="fa-solid fa-trash" /></button></div>
          <strong>{{ task.title }}</strong>
          <p v-if="task.details">{{ task.details }}</p>
          <footer><span><i class="fa-solid fa-folder" /> {{ taskProjectName(task) }}</span><time>{{ sessionDate(task.updatedAt) }}</time></footer>
        </article>
        <div v-if="!column.tasks.length" class="task-column-empty"><i class="fa-solid fa-sparkles" /><span>Nada por aqui</span></div>
      </div>
    </section>
  </div>
  <div v-else class="empty-panel page-empty"><EnaMask stage="curious" :size="56" />
    <strong>{{ taskSearchTerm ? 'Nenhuma tarefa encontrada' : taskSprintFilter === 'current' ? 'Sprint livre por enquanto' : taskSprintFilter === 'backlog' ? 'Backlog zerado' : 'Sua lista está limpa' }}</strong>
    <span>{{ taskSearchTerm ? 'Tente outro termo ou limpe a busca.' : 'Adicione uma tarefa acima; ela será salva localmente.' }}</span>
    <button v-if="taskSprintFilter !== 'all'" class="panel-action" type="button" @click="emit('update:taskSprintFilter', 'all')">Ver todas as tarefas</button>
  </div>
</template>
