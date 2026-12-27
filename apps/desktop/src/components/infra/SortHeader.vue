<script setup lang="ts">
import type { SortDir } from "../../lib/sort.js";

defineProps<{ label: string; active: boolean; dir: SortDir }>();
defineEmits<{ sort: [] }>();
</script>

<template>
  <th :aria-sort="active ? (dir === 'asc' ? 'ascending' : 'descending') : 'none'">
    <button type="button" class="sort-header" :class="{ active }" @click="$emit('sort')">
      {{ label }}<i class="fa-solid" :class="active ? (dir === 'asc' ? 'fa-chevron-up' : 'fa-chevron-down') : 'fa-sort'" aria-hidden="true" />
    </button>
  </th>
</template>

<style scoped>
.sort-header { display: inline-flex; align-items: center; gap: 5px; padding: 0; border: 0; color: var(--text-faint); background: transparent; cursor: pointer; font: inherit; letter-spacing: inherit; text-transform: inherit; }
.sort-header:hover, .sort-header.active { color: var(--text); }
.sort-header i { font-size: 8px; opacity: .6; }
.sort-header.active i { color: var(--accent-soft); opacity: 1; }
</style>
