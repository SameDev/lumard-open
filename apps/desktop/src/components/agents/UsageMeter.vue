<script setup lang="ts">
import { t } from "../../i18n/index.js";
import type { AgentUsage } from "@lumard/contracts";
import { formatElapsed } from "../../lib/agentReview.js";
import { agentNames, usageWarning } from "../../lib/mission.js";
import AgentMark from "./AgentMark.vue";

defineProps<{ usage: AgentUsage; now: number }>();
</script>

<template>
  <div class="usage">
    <AgentMark :agent="usage.agent" group="open" class="usage-mark" />
    <div v-for="window in usage.windows" :key="window.label" class="window" :class="{ high: window.usedPercent >= usageWarning }" :title="t('agents.usageTitle', { agent: agentNames[usage.agent] ?? usage.agent, percent: Math.round(window.usedPercent), label: window.label, reset: formatElapsed(Date.parse(window.resetsAt) - now) })">
      <span>{{ window.label }}</span>
      <progress :value="window.usedPercent" max="100" :aria-label="t('agents.usageLabel', { label: window.label })" />
      <strong>{{ Math.round(window.usedPercent) }}%</strong>
    </div>
  </div>
</template>

<style scoped>
.usage { display: flex; align-items: center; gap: 14px; min-width: 0; height: 34px; }
.usage-mark { --size: 16px; }
.usage-mark :deep(svg) { opacity: 1; }
.window { display: flex; flex: 1; align-items: center; gap: 7px; min-width: 0; color: var(--text-dim); font-family: var(--font-mono); font-size: 13px; font-variant-numeric: tabular-nums; }
strong { min-width: 4ch; color: var(--text); font-weight: 400; text-align: right; }
progress { flex: 1; min-width: 0; height: 5px; overflow: hidden; border: 0; border-radius: 2px; background: var(--hairline-strong); appearance: none; }
progress::-webkit-progress-bar { background: var(--hairline-strong); }
progress::-webkit-progress-value { background: var(--text-dim); }
.high strong { color: var(--warn); font-weight: 600; }
.high progress::-webkit-progress-value { background: var(--warn); }
</style>
