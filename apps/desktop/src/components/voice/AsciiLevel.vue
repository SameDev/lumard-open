<script setup lang="ts">
import { computed } from "vue";
import { asciiSpectrum } from "../../lib/voiceStage.js";

const props = defineProps<{ levels: number[]; columns: number; rows?: number; live: boolean; label: string }>();

const lines = computed(() => asciiSpectrum(props.live ? props.levels : [], props.columns, props.rows ?? 6));
</script>

<template>
  <pre class="ascii-level" :class="{ live }" role="img" :aria-label="label">{{ lines.join("\n") }}</pre>
</template>

<style scoped>
.ascii-level {
  margin: 0;
  color: var(--stone);
  font-family: var(--font-mono);
  font-size: 14px;
  line-height: 1.05;
  letter-spacing: 0.05em;
  white-space: pre;
  user-select: none;
}

.ascii-level.live {
  color: var(--text);
}
</style>
