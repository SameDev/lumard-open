<script setup lang="ts">
import { computed } from "vue";
import EnaMask from "../voice/EnaMask.vue";

const props = defineProps<{ label: string; values: Array<number | null>; max?: number; format: (value: number) => string }>();

const width = 300;
const height = 70;

const points = computed(() => {
  const numbers = props.values.map((value) => value ?? 0);
  const ceiling = props.max ?? Math.max(1, ...numbers) * 1.15;
  const step = numbers.length > 1 ? width / (numbers.length - 1) : 0;
  return numbers.map((value, index) => ({ x: index * step, y: height - Math.min(1, value / ceiling) * (height - 4) - 2 }));
});

const line = computed(() => points.value.map((point) => `${point.x.toFixed(1)},${point.y.toFixed(1)}`).join(" "));
const area = computed(() => `0,${height} ${line.value} ${points.value.at(-1)?.x ?? 0},${height}`);
const ceilingLabel = computed(() => {
  const numbers = props.values.map((value) => value ?? 0);
  return props.format(props.max ?? Math.max(1, ...numbers) * 1.15);
});
const latest = computed(() => props.values.at(-1) ?? null);
const ready = computed(() => props.values.length > 1);
</script>

<template>
  <div class="series">
    <div class="series-head">
      <b>{{ label }}</b>
      <span>{{ latest === null ? "—" : format(latest) }}</span>
    </div>
    <div v-if="ready" class="plot">
    <span class="cota cota-top">{{ ceilingLabel }}</span>
    <span class="cota cota-bottom">{{ format(0) }}</span>
    <svg :viewBox="`0 0 ${width} ${height}`" preserveAspectRatio="none" role="img" :aria-label="`${label}, últimas ${values.length} leituras`">
      <line v-for="level in [0.25, 0.5, 0.75]" :key="level" class="grid" x1="0" x2="300" :y1="height * level" :y2="height * level" />
      <line v-for="column in [1, 2, 3, 4, 5]" :key="`c${column}`" class="grid grid-vertical" :x1="(width / 6) * column" :x2="(width / 6) * column" y1="0" :y2="height" />
      <polygon class="area" :points="area" />
      <polyline class="trace" :points="line" />
    </svg>
    </div>
    <p v-else class="waiting"><EnaMask stage="thinking" :size="32" />coletando leituras…</p>
  </div>
</template>

<style scoped>
.series {
  display: grid;
  gap: 6px;
}

.series-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
}

.series-head b {
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.16em;
  text-transform: uppercase;
}

.series-head span {
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.plot {
  position: relative;
}

.plot svg {
  animation: series-reveal 1s var(--ease) both;
}

@keyframes series-reveal {
  from { clip-path: inset(0 100% 0 0); }
  to { clip-path: inset(0 0 0 0); }
}

svg {
  width: 100%;
  height: 70px;
  overflow: visible;
}

.cota {
  position: absolute;
  right: 4px;
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 9px;
  font-variant-numeric: tabular-nums;
  pointer-events: none;
}

.cota-top { top: 1px; }
.cota-bottom { bottom: 1px; }

.grid-vertical {
  stroke-dasharray: 1 3;
}

.grid {
  stroke: var(--rule);
  stroke-width: 1;
  vector-effect: non-scaling-stroke;
}

.area {
  fill: var(--accent-glow);
  opacity: 0.35;
}

.trace {
  fill: none;
  stroke: var(--accent);
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;
}

.waiting {
  display: grid;
  gap: 8px;
  align-content: center;
  justify-items: center;
  height: 70px;
  margin: 0;
  place-items: center;
  color: var(--text-faint);
  font-size: 12px;
}
</style>
