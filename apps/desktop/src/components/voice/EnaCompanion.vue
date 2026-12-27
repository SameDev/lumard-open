<script setup lang="ts">
import { computed } from "vue";
import { useEna } from "../../composables/useEna.js";
import { cubePose, isGlancing } from "../../lib/enaCube.js";
import type { EnaMood } from "../../lib/voiceStage.js";
import EnaCube from "./EnaCube.vue";
import EnaMask from "./EnaMask.vue";

const props = withDefaults(defineProps<{ base: EnaMood; size?: number; level?: number; bubble?: boolean; reactive?: boolean; cube?: boolean; side?: "left" | "right" | "top" }>(), { size: 64, level: 0, bubble: true, reactive: true, cube: false, side: "left" });
const { moodFor, bubble: bubbleText } = useEna();

const mood = computed(() => (props.reactive ? moodFor(props.base) : props.base));
const text = computed(() => (props.bubble && props.reactive ? bubbleText.value : ""));
const pose = computed(() => cubePose(mood.value));
const glance = computed(() => (props.cube && isGlancing(mood.value) ? { x: 1, y: -0.1 } : null));
const cubeSize = computed(() => Math.round(props.size * 0.95));
</script>

<template>
  <span class="ena-companion" :class="[`bubble-${side}`, { 'with-cube': cube }]" :style="{ '--link-gap': `${pose.gap}px` }">
    <Transition name="ena-bubble"><span v-if="text" class="ena-bubble" role="status">{{ text }}</span></Transition>
    <EnaMask :stage="mood" :level="props.level" :size="props.size" :glance="glance" />
    <template v-if="cube">
      <span class="ena-link" :class="`link-${pose.link} tint-${pose.tint}`" aria-hidden="true" />
      <EnaCube :mood="mood" :level="props.level" :size="cubeSize" />
    </template>
  </span>
</template>

<style scoped>
.ena-companion { position: relative; display: inline-flex; align-items: center; }
.ena-link { --link-color: var(--text-faint); flex: 0 0 auto; width: var(--link-gap); height: 1px; transition: width 0.45s var(--ease), opacity 0.3s var(--ease); }
.ena-link.tint-accent { --link-color: var(--accent); }
.ena-link.tint-ok { --link-color: var(--ok); }
.ena-link.tint-warn { --link-color: var(--warn); }
.ena-link.tint-danger { --link-color: var(--danger); }
.link-off { background: var(--link-color); opacity: 0.35; }
.link-flow { background: repeating-linear-gradient(90deg, var(--link-color) 0 3px, transparent 3px 6px); background-size: 6px 1px; animation: ena-link-flow 0.45s linear infinite; }
.link-broken { background: linear-gradient(90deg, var(--link-color) 0 30%, transparent 30% 70%, var(--link-color) 70% 100%); animation: ena-link-flicker 0.9s steps(1) infinite; }
@keyframes ena-link-flow { to { background-position: 6px 0; } }
@keyframes ena-link-flicker { 0%, 100% { opacity: 1; } 55% { opacity: 0.25; } }
@media (max-width: 480px) { .with-cube .ena-link, .with-cube :deep(.ena-cube) { display: none; } }
.ena-bubble { position: absolute; z-index: 5; width: max-content; max-width: 220px; padding: 6px 10px; border: 1px solid var(--accent-dim); background: var(--surface-0); color: var(--text); font-size: 12px; line-height: 1.35; pointer-events: none; }
.bubble-left .ena-bubble { right: calc(100% + 8px); bottom: 20%; border-radius: 10px 10px 2px 10px; }
.bubble-right .ena-bubble { left: calc(100% + 8px); bottom: 20%; border-radius: 10px 10px 10px 2px; }
.bubble-top .ena-bubble { bottom: calc(100% + 6px); left: 50%; translate: -50% 0; border-radius: 10px 10px 10px 2px; }
.ena-bubble-enter-active, .ena-bubble-leave-active { transition: opacity 0.2s var(--ease), transform 0.2s var(--ease); }
.ena-bubble-enter-from, .ena-bubble-leave-to { opacity: 0; transform: translateY(4px); }
@media (prefers-reduced-motion: reduce) { .ena-bubble-enter-active, .ena-bubble-leave-active { transition: none; } }
</style>
