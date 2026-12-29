<script setup lang="ts">
import { t } from "../../i18n/index.js";
import Ele from "../mascot/Ele.vue";
import type { Memory } from "@lumard/contracts";
import { categoryLabel } from "../../composables/useMemories.js";

defineProps<{
  memories: Memory[];
  memoryForm: { category: Memory["category"]; title: string; content: string };
  editForm: { category: Memory["category"]; title: string; content: string };
  editingMemoryId: string | null;
  focusedMemoryId: string | null;
  sessionDate: (value: string) => string;
}>();

const emit = defineEmits<{ save: []; edit: [memory: Memory]; cancelEdit: []; update: []; delete: [memory: Memory] }>();
</script>

<template>
  <div class="section-heading"><h1>{{ t("settings.memory") }}</h1><p>{{ t("memories.intro") }}</p></div>
  <form class="workspace-form memory-form" @submit.prevent="emit('save')">
    <div class="form-controls">
      <select v-model="memoryForm.category" class="select" :aria-label="t('memories.categoryLabel')">
        <option value="identity">{{ t("memories.identity") }}</option>
        <option value="project">{{ t("memories.project") }}</option>
        <option value="preference">{{ t("memories.preference") }}</option>
        <option value="procedure">{{ t("memories.procedure") }}</option>
        <option value="decision">{{ t("memories.decision") }}</option>
        <option value="person">{{ t("memories.person") }}</option>
        <option value="idea">{{ t("memories.idea") }}</option>
        <option value="pending">{{ t("memories.pending") }}</option>
        <option value="knowledge">{{ t("memories.knowledge") }}</option>
      </select>
      <input v-model="memoryForm.title" required maxlength="120" :placeholder="t('memories.titlePlaceholder')" />
    </div>
    <textarea v-model="memoryForm.content" required maxlength="10000" rows="4" :placeholder="t('memories.contentPlaceholder')" />
    <button class="panel-action primary-action" type="submit"><i class="icon-[lucide--save]" /> {{ t("memories.save") }}</button>
  </form>
  <div v-if="memories.length" class="memory-list">
    <article v-for="memory in memories" :key="memory.id" :data-memory-id="memory.id" class="memory-card" :class="{ 'search-highlight': focusedMemoryId === memory.id }">
      <template v-if="editingMemoryId === memory.id">
        <form class="memory-edit-form" @submit.prevent="emit('update')">
          <div class="form-controls"><select v-model="editForm.category" class="select" :aria-label="t('memories.editCategoryLabel')"><option value="identity">{{ t("memories.identity") }}</option><option value="preference">{{ t("memories.preference") }}</option><option value="procedure">{{ t("memories.procedure") }}</option><option value="project">{{ t("memories.project") }}</option><option value="decision">{{ t("memories.decision") }}</option><option value="person">{{ t("memories.person") }}</option><option value="idea">{{ t("memories.idea") }}</option><option value="pending">{{ t("memories.pending") }}</option><option value="knowledge">{{ t("memories.knowledge") }}</option></select><input v-model="editForm.title" required maxlength="120" :aria-label="t('memories.titleLabel')" /></div>
          <textarea v-model="editForm.content" required maxlength="10000" rows="5" :aria-label="t('memories.contentLabel')" />
          <div class="memory-edit-actions"><button class="panel-action primary-action" type="submit"><i class="icon-[lucide--check]" /> {{ t("common.saveChanges") }}</button><button class="panel-action" type="button" @click="emit('cancelEdit')">{{ t("common.cancel") }}</button></div>
        </form>
      </template>
      <template v-else>
        <div class="memory-card-heading"><span class="memory-category">{{ categoryLabel(memory.category) }}</span><div class="memory-card-actions"><button class="quiet-icon" type="button" :aria-label="t('memories.editNamed', { title: memory.title })" :title="t('memories.edit')" @click="emit('edit', memory)"><i class="icon-[lucide--pencil]" /></button><button class="quiet-icon danger" type="button" :aria-label="t('memories.deleteNamed', { title: memory.title })" @click="emit('delete', memory)"><i class="icon-[lucide--trash-2]" /></button></div></div>
        <h2>{{ memory.title }}</h2>
        <p>{{ memory.content }}</p>
        <small>{{ t("memories.savedOn", { date: sessionDate(memory.updatedAt) }) }}<template v-if="memory.sourceSessionTitle">{{ t("memories.sourceChat", { title: memory.sourceSessionTitle }) }}</template><template v-if="memory.basis"> · <span :title="memory.evidence ? t('memories.evidence', { evidence: memory.evidence }) : undefined">{{ memory.basis === 'inferred' ? t("memories.inferred") : t("memories.proposed") }}</span></template></small>
      </template>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" /><strong>{{ t("memories.empty") }}</strong><span>{{ t("memories.emptyHint") }}</span></div>
</template>
