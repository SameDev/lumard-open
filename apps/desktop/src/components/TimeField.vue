<script setup lang="ts">
import { t } from "../i18n/index.js";
const model = defineModel<string>({ required: true });
</script>

<template>
  <span class="time-field" :class="{ empty: !model }">
    <input v-model="model" type="time" />
    <span aria-hidden="true">{{ t("common.noTime") }}</span>
  </span>
</template>

<style scoped>
/* WebKit draws the current time in an empty field, which reads as a real schedule. */
.time-field { position: relative; display: inline-grid; min-width: 140px; }
.time-field > input { width: 100%; }
.time-field > span { position: absolute; inset: 0 auto 0 13px; display: none; align-items: center; color: var(--text-dim); pointer-events: none; }
.empty:not(:focus-within) > span { display: flex; }
.empty:not(:focus-within) > input::-webkit-datetime-edit { opacity: 0; }
</style>
