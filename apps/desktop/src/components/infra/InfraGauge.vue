<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useCountUp } from "../../composables/useCountUp.js";

const props = defineProps<{ label: string; percent: number | null; detail: string }>();

const radius = 46;
const circumference = 2 * Math.PI * radius;
const sweep = 0.75;

const shown = ref(false);
onMounted(() => requestAnimationFrame(() => { shown.value = true; }));

const fraction = computed(() => (shown.value && props.percent !== null ? props.percent / 100 : 0));
const dash = computed(() => `${circumference * sweep * fraction.value} ${circumference}`);
const critical = computed(() => (props.percent ?? 0) >= 90);
const ticks = [0, 25, 50, 75, 100].map((value) => {
  const angle = ((135 + (value / 100) * 270) * Math.PI) / 180;
  return { value, x: 60 + 62 * Math.cos(angle), y: 60.5 + 62 * Math.sin(angle) };
});
const limitAngle = ((135 + 0.9 * 270) * Math.PI) / 180;
const limit = {
  x1: 60 + 40 * Math.cos(limitAngle),
  y1: 60 + 40 * Math.sin(limitAngle),
  x2: 60 + 58 * Math.cos(limitAngle),
  y2: 60 + 58 * Math.sin(limitAngle)
};
const percentShown = useCountUp(() => props.percent ?? 0, 1100);
const numeral = computed(() => (props.percent === null ? "—" : String(Math.round(percentShown.value))));
</script>

<template>
  <figure class="gauge" :class="{ critical }">
    <svg viewBox="-12 -12 144 144" role="img" :aria-label="`${label}: ${percent === null ? 'sem leitura' : `${Math.round(percent)}%`}`">
      <g class="dial">
        <circle class="ticks" cx="60" cy="60" r="56" />
        <circle class="track" cx="60" cy="60" :r="radius" :stroke-dasharray="`${circumference * sweep} ${circumference}`" />
        <circle class="arc" cx="60" cy="60" :r="radius" :stroke-dasharray="dash" />
      </g>
      <line class="limit" :x1="limit.x1" :y1="limit.y1" :x2="limit.x2" :y2="limit.y2" />
      <text v-for="tick in ticks" :key="tick.value" class="cota" :x="tick.x" :y="tick.y" text-anchor="middle" dominant-baseline="middle">{{ tick.value }}</text>
    </svg>
    <div class="reading">
      <strong>{{ numeral }}<small v-if="percent !== null">%</small></strong>
    </div>
    <figcaption>
      <b>{{ label }}</b>
      <span>{{ detail }}</span>
    </figcaption>
  </figure>
</template>

<style scoped>
.gauge {
  position: relative;
  display: grid;
  justify-items: center;
  margin: 0;
}

svg {
  width: 100%;
  max-width: 148px;
}

.dial {
  transform: rotate(135deg);
  transform-origin: 60px 60px;
}

.cota {
  fill: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 7px;
}

.limit {
  stroke: var(--text-dim);
  stroke-width: 1.5;
}

circle {
  fill: none;
}

.ticks {
  stroke: var(--stone);
  stroke-width: 1.5;
  stroke-dasharray: 1 5.04;
  opacity: 0.6;
}

.track {
  stroke: var(--rule);
  stroke-width: 9;
  stroke-linecap: butt;
}

.arc {
  stroke: var(--accent);
  stroke-width: 9;
  stroke-linecap: butt;
  transition: stroke-dasharray 1.1s cubic-bezier(0.16, 1, 0.3, 1), stroke 0.2s;
}

.critical .arc {
  stroke: var(--danger);
}

.reading {
  position: absolute;
  inset: 0 0 auto;
  display: grid;
  height: min(148px, 100%);
  place-items: center;
  pointer-events: none;
}

.reading strong {
  font-family: var(--font-display);
  font-size: 30px;
  font-weight: 300;
  letter-spacing: -0.04em;
  font-variant-numeric: tabular-nums;
}

.reading small {
  margin-left: 1px;
  color: var(--text-dim);
  font-size: 13px;
  font-weight: 400;
}

figcaption {
  display: grid;
  gap: 2px;
  margin-top: -6px;
  text-align: center;
}

figcaption b {
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.16em;
  text-transform: uppercase;
}

figcaption span {
  color: var(--text-dim);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

@media (prefers-reduced-motion: reduce) {
  .arc {
    transition: none;
  }
}
</style>
