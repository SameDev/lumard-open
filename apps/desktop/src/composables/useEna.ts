import { computed, ref } from "vue";
import { resolveMood, type EnaReaction } from "../lib/ena.js";
import type { EnaMood } from "../lib/voiceStage.js";

const reaction = ref<EnaReaction | null>(null);
const lastActivity = ref(Date.now());
const clock = ref(Date.now());
let holdTimer: number | undefined;
let clockTimer: number | undefined;

function react(next: EnaReaction) {
  lastActivity.value = Date.now();
  reaction.value = next;
  if (holdTimer !== undefined) window.clearTimeout(holdTimer);
  holdTimer = window.setTimeout(() => {
    reaction.value = null;
    holdTimer = undefined;
  }, next.holdMs);
}

function touch() {
  lastActivity.value = Date.now();
  clock.value = lastActivity.value;
}

function startClock() {
  if (clockTimer !== undefined) return;
  clockTimer = window.setInterval(() => { clock.value = Date.now(); }, 15_000);
}

export function useEna() {
  startClock();
  const idleMs = computed(() => Math.max(0, clock.value - lastActivity.value));
  const bubble = computed(() => reaction.value?.bubble ?? "");
  const moodFor = (base: EnaMood) => resolveMood(base, reaction.value, idleMs.value);
  return { reaction, bubble, moodFor, react, touch };
}
