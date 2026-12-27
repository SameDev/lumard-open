<script setup lang="ts">
import { computed } from "vue";
import { useVisibleTicker } from "../composables/useVisibleTicker.js";

const frames = ["|", "/", "-", "\\"];
const tick = useVisibleTicker(110);
const frame = computed(() => frames[tick.value % frames.length]);
</script>

<template>
  <span class="ascii-spinner" aria-hidden="true">{{ frame }}</span>
</template>

<style scoped>
.ascii-spinner {
  display: inline-block;
  width: 1ch;
  color: var(--accent);
  font-family: var(--font-mono);
  font-weight: 700;
  line-height: 1;
  text-align: center;
}
</style>
