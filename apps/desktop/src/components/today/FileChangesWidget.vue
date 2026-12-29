<script setup lang="ts">
import { t } from "../../i18n/index.js";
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
  <section v-if="changes.length || error" class="ruled" :aria-label="t('fileChanges.label')">
    <header><h2>{{ t("fileChanges.title") }}</h2> <span>{{ changes.length }}</span></header>
    <ul class="margin-files">
      <li v-for="change in visible" :key="change.id">
        <p :title="change.path"><strong>{{ change.path.split("/").pop() }}</strong><small>{{ change.created ? t("fileChanges.created") : t("fileChanges.edited") }} · {{ sessionDate(change.createdAt) }}, {{ clockLabel(change.createdAt) }}</small></p>
        <button type="button" class="action-link" :disabled="undoingId !== null" :aria-label="t('fileChanges.undoNamed', { path: change.path })" @click="undo(change)">{{ undoingId === change.id ? t("fileChanges.undoing") : t("fileChanges.undo") }}</button>
      </li>
    </ul>
    <button v-if="changes.length > collapsedCount" type="button" class="action-link" :aria-expanded="expanded" @click="expanded = !expanded">{{ expanded ? t("common.showLess") : t("fileChanges.showAll", { count: changes.length }) }}</button>
    <p v-if="error" class="log-error" role="status">{{ error }}</p>
  </section>
</template>
