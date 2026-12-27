<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useFileChanges } from "../../composables/useFileChanges.js";
import { clockLabel } from "../../composables/useToday.js";

const props = defineProps<{ refreshKey: unknown; sessionDate: (value: string) => string }>();

const collapsedCount = 4;
const { changes, error, undoingId, load, undo, start, stop } = useFileChanges();
const expanded = ref(false);
const visible = computed(() => expanded.value ? changes.value : changes.value.slice(0, collapsedCount));

watch(() => props.refreshKey, load);
onMounted(start);
onUnmounted(stop);
</script>

<template>
  <section v-if="changes.length || error" class="margin-block" aria-label="Arquivos que o Lumard alterou">
    <h2><span class="h-title"><i class="fa-solid fa-clock-rotate-left h-icon" aria-hidden="true" />Arquivos alterados</span> <span>{{ changes.length }}</span></h2>
    <ul class="margin-files">
      <li v-for="change in visible" :key="change.id">
        <p :title="change.path"><strong>{{ change.path.split("/").pop() }}</strong><small>{{ change.created ? "criado" : "alterado" }} · {{ sessionDate(change.createdAt) }}, {{ clockLabel(change.createdAt) }}</small></p>
        <button type="button" class="log-link" :disabled="undoingId !== null" :aria-label="`Desfazer alteração em ${change.path}`" @click="undo(change)">{{ undoingId === change.id ? "desfazendo…" : "desfazer" }}</button>
      </li>
    </ul>
    <button v-if="changes.length > collapsedCount" type="button" class="log-link" :aria-expanded="expanded" @click="expanded = !expanded">{{ expanded ? "mostrar menos" : `ver todos (${changes.length})` }}</button>
    <p v-if="error" class="log-error" role="status">{{ error }}</p>
  </section>
</template>
