<script setup lang="ts">
import EnaMask from "../voice/EnaMask.vue";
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
  <div class="section-heading"><h1><i class="fa-solid fa-brain h-icon" aria-hidden="true" />Memória</h1><p>Notas que você salva entram no contexto das conversas do Lumard. Nada é capturado silenciosamente.</p></div>
  <form class="workspace-form memory-form" @submit.prevent="emit('save')">
    <div class="form-controls">
      <select v-model="memoryForm.category" class="select select-bordered select-sm" aria-label="Categoria da memória">
        <option value="identity">Identidade</option>
        <option value="project">Projeto</option>
        <option value="preference">Preferência</option>
        <option value="procedure">Procedimento</option>
        <option value="decision">Decisão</option>
        <option value="person">Pessoa</option>
        <option value="idea">Ideia</option>
        <option value="pending">Pendência</option>
        <option value="knowledge">Conhecimento</option>
      </select>
      <input v-model="memoryForm.title" required maxlength="120" placeholder="Título curto" />
    </div>
    <textarea v-model="memoryForm.content" required maxlength="10000" rows="4" placeholder="O que vale a pena lembrar?" />
    <button class="panel-action primary-action" type="submit"><i class="fa-solid fa-floppy-disk" /> Salvar memória</button>
  </form>
  <div v-if="memories.length" class="memory-list">
    <article v-for="memory in memories" :key="memory.id" :data-memory-id="memory.id" class="memory-card" :class="{ 'search-highlight': focusedMemoryId === memory.id }">
      <template v-if="editingMemoryId === memory.id">
        <form class="memory-edit-form" @submit.prevent="emit('update')">
          <div class="form-controls"><select v-model="editForm.category" class="select select-bordered select-sm" aria-label="Categoria da memória editada"><option value="identity">Identidade</option><option value="preference">Preferência</option><option value="procedure">Procedimento</option><option value="project">Projeto</option><option value="decision">Decisão</option><option value="person">Pessoa</option><option value="idea">Ideia</option><option value="pending">Pendência</option><option value="knowledge">Conhecimento</option></select><input v-model="editForm.title" required maxlength="120" aria-label="Título da memória" /></div>
          <textarea v-model="editForm.content" required maxlength="10000" rows="5" aria-label="Conteúdo da memória" />
          <div class="memory-edit-actions"><button class="panel-action primary-action" type="submit"><i class="fa-solid fa-check" /> Salvar alterações</button><button class="panel-action" type="button" @click="emit('cancelEdit')">Cancelar</button></div>
        </form>
      </template>
      <template v-else>
        <div class="memory-card-heading"><span class="memory-category">{{ categoryLabel(memory.category) }}</span><div class="memory-card-actions"><button class="quiet-icon" type="button" :aria-label="`Editar ${memory.title}`" title="Editar memória" @click="emit('edit', memory)"><i class="fa-solid fa-pen" /></button><button class="quiet-icon danger" type="button" :aria-label="`Apagar ${memory.title}`" @click="emit('delete', memory)"><i class="fa-solid fa-trash" /></button></div></div>
        <h2>{{ memory.title }}</h2>
        <p>{{ memory.content }}</p>
        <small>Salva em {{ sessionDate(memory.updatedAt) }} · usada como contexto<template v-if="memory.sourceSessionTitle"> · vinda de "{{ memory.sourceSessionTitle }}"</template><template v-if="memory.basis"> · <span :title="memory.evidence ? `Você disse: “${memory.evidence}”` : undefined">{{ memory.basis === 'inferred' ? 'inferida pelo Lumard, confirmada por você' : 'proposta pelo Lumard, confirmada por você' }}</span></template></small>
      </template>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><EnaMask stage="curious" :size="56" /><strong>Memória ainda vazia</strong><span>Registre preferências e decisões importantes para reaproveitá-las nas conversas.</span></div>
</template>
