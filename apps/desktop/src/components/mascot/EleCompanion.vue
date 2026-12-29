<script setup lang="ts">
import { computed } from "vue";
import { useEle } from "../../composables/useEle.js";
import type { EleMood } from "../../lib/voiceStage.js";
import Ele from "./Ele.vue";

const props = withDefaults(defineProps<{ base: EleMood; size?: number; bubble?: boolean; reactive?: boolean; talk?: boolean; side?: "left" | "right" | "top" }>(), { size: 56, bubble: true, reactive: true, talk: false, side: "left" });
const { moodFor, bubble: bubbleText } = useEle();

const mood = computed(() => (props.reactive ? moodFor(props.base) : props.base));
const text = computed(() => (props.bubble && props.reactive ? bubbleText.value : ""));
</script>

<template>
  <span class="ele-companion" :class="`bubble-${side}`">
    <Transition name="ele-bubble"><span v-if="text" class="ele-bubble" role="status">{{ text }}</span></Transition>
    <Ele :mood="mood" :size="size ?? 56" :talk="talk ?? false" />
  </span>
</template>

<style scoped>
.ele-companion { position: relative; display: inline-flex; align-items: center; }
.ele-bubble { position: absolute; z-index: 5; width: max-content; max-width: 220px; padding: 7px 11px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--bg); font-size: 13px; line-height: 1.35; pointer-events: none; }
.bubble-left .ele-bubble { right: calc(100% + 8px); bottom: 20%; }
.bubble-right .ele-bubble { left: calc(100% + 8px); bottom: 20%; }
.bubble-top .ele-bubble { bottom: calc(100% + 8px); left: 0; }
.ele-bubble-enter-active, .ele-bubble-leave-active { transition: opacity .18s var(--ease), transform .18s var(--ease); }
.ele-bubble-enter-from, .ele-bubble-leave-to { opacity: 0; transform: translateY(4px); }
@media (prefers-reduced-motion: reduce) { .ele-bubble-enter-active, .ele-bubble-leave-active { transition: none; } }
</style>
