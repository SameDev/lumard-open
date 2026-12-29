<script setup lang="ts">
import { t } from "../i18n/index.js";
</script>

<template>
  <span class="bauhaus-loader" role="status" :aria-label="t('common.loading')">
    <svg viewBox="0 0 48 16" aria-hidden="true">
      <circle class="b1" cx="8" cy="8" r="5" />
      <rect class="b2" x="19" y="3" width="10" height="10" />
      <polygon class="b3" points="40,2 46,14 34,14" />
    </svg>
  </span>
</template>

<style scoped>
.bauhaus-loader {
  display: inline-block;
  width: 48px;
  height: 16px;
}

svg {
  display: block;
  overflow: visible;
}

circle, rect, polygon {
  fill: none;
  stroke: var(--text-dim);
  stroke-width: 1.4;
  transform-box: fill-box;
  transform-origin: center;
}

.b1 { animation: bl-pulse 1.2s ease-in-out infinite; }
.b2 { animation: bl-turn 1.2s steps(1) infinite; animation-delay: .2s; }
.b3 { animation: bl-flip 1.2s ease-in-out infinite; animation-delay: .4s; }

@keyframes bl-pulse { 50% { transform: scale(1.5); fill: var(--stone); } }
@keyframes bl-turn { 0% { transform: rotate(0); } 33% { transform: rotate(45deg); fill: var(--stone); } 66% { transform: rotate(90deg); } }
@keyframes bl-flip { 50% { transform: scaleY(-1); fill: var(--stone); } }
</style>
