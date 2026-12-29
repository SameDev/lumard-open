<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { chatTitle } from "../../lib/chatTitle.js";
import { ref } from "vue";
import type { Memory, Project, Session, Task } from "@lumard/contracts";

defineProps<{
  open: boolean;
  query: string;
  results: { sessions: Session[]; projects: Project[]; tasks: Task[]; memories: Memory[] };
  resultsEmpty: boolean;
}>();

const emit = defineEmits<{
  "update:query": [value: string];
  close: [];
  selectSession: [item: Session];
  selectProject: [item: Project];
  selectTask: [item: Task];
  selectMemory: [item: Memory];
}>();

const inputEl = ref<HTMLInputElement | null>(null);
defineExpose({ focus: () => inputEl.value?.focus() });
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div class="command-palette">
      <div class="command-palette-input">
        <i class="icon-[lucide--search]" />
        <input ref="inputEl" :value="query" type="text" :placeholder="t('palette.placeholder')" @input="emit('update:query', ($event.target as HTMLInputElement).value)" @keydown.esc="emit('close')" />
        <kbd>Esc</kbd>
      </div>
      <div class="command-palette-results">
        <p v-if="query.trim().length < 2" class="empty-hint">{{ t("palette.minLength") }}</p>
        <template v-else-if="!resultsEmpty">
          <div v-if="results.sessions.length" class="command-group"><p class="nav-label">{{ t("nav.chats") }}</p><button v-for="item in results.sessions" :key="item.id" type="button" class="command-result" @click="emit('selectSession', item)"><i class="icon-[lucide--message-square]" />{{ chatTitle(item.title) }}</button></div>
          <div v-if="results.projects.length" class="command-group"><p class="nav-label">{{ t("nav.projects") }}</p><button v-for="item in results.projects" :key="item.id" type="button" class="command-result" @click="emit('selectProject', item)"><i class="icon-[lucide--folder]" />{{ item.name }}</button></div>
          <div v-if="results.tasks.length" class="command-group"><p class="nav-label">{{ t("nav.tasks") }}</p><button v-for="item in results.tasks" :key="item.id" type="button" class="command-result" @click="emit('selectTask', item)"><i class="icon-[lucide--list-checks]" />{{ item.title }}</button></div>
          <div v-if="results.memories.length" class="command-group"><p class="nav-label">{{ t("settings.memory") }}</p><button v-for="item in results.memories" :key="item.id" type="button" class="command-result" @click="emit('selectMemory', item)"><i class="icon-[lucide--brain]" />{{ item.title }}</button></div>
        </template>
        <p v-else class="empty-hint">{{ t("palette.empty") }}</p>
      </div>
    </div>
  </div>
</template>
