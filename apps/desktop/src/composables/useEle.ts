import { computed, ref } from "vue";
import { resolveMood, type EleReaction } from "../lib/ele.js";
import type { EleMood } from "../lib/voiceStage.js";

const reaction = ref<EleReaction | null>(null);
const lastActivity = ref(Date.now());
const clock = ref(Date.now());
let holdTimer: number | undefined;
let clockTimer: number | undefined;

function react(next: EleReaction) {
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

export function useEle() {
  startClock();
  const idleMs = computed(() => Math.max(0, clock.value - lastActivity.value));
  const bubble = computed(() => reaction.value?.bubble ?? "");
  const moodFor = (base: EleMood) => resolveMood(base, reaction.value, idleMs.value);
  return { reaction, bubble, moodFor, react, touch };
}
