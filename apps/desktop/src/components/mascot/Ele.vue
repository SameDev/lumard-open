<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
import { computed, onUnmounted, ref } from "vue";
import { useEleClock } from "../../composables/useEleClock.js";
import { useTheme } from "../../composables/useTheme.js";
import { gazeToward } from "../../lib/ele.js";
import { eleLayers, elePose, type ElePose } from "../../lib/eleSprite.js";
import type { EleMood } from "../../lib/voiceStage.js";

const props = withDefaults(defineProps<{ mood: EleMood; size?: number; talk?: boolean }>(), { size: 56, talk: false });

const moodNames: Record<ElePose, MessageKey> = { calm: "ele.calm", waiting: "ele.waiting", working: "ele.working", thinking: "ele.thinking", speaking: "ele.speaking", happy: "ele.happy", error: "ele.error", sleeping: "ele.sleeping" };
const lines: Record<ElePose, MessageKey> = {
  calm: "ele.calmLine",
  waiting: "ele.waitingLine",
  working: "ele.workingLine",
  thinking: "ele.thinkingLine",
  speaking: "ele.speakingLine",
  happy: "ele.happyLine",
  error: "ele.errorLine",
  sleeping: "ele.sleepingLine"
};
const line = computed(() => (props.mood === "sleeping" ? t("ele.napLine") : props.mood === "muted" ? t("ele.mutedLine") : t(lines[pose.value])));
const fills = { ink: "#161616", body: "#fff", tail: "#db582a" };

const root = ref<HTMLElement | null>(null);
const { tick, pointer, still } = useEleClock();
const { resolvedTheme } = useTheme();
const pose = computed(() => elePose(props.mood));
const gaze = computed(() => {
  if (!root.value || !pointer.value || still.value) return { x: 0, y: 0 };
  return gazeToward(pointer.value, root.value.getBoundingClientRect());
});
const layers = computed(() => eleLayers(pose.value, still.value ? 0 : tick.value, gaze.value, resolvedTheme.value === "dark"));

const spoken = ref("");
const below = ref(false);
const position = ref<Record<string, string>>({});
let typing: number | undefined;

function hush() {
  if (typing !== undefined) window.clearInterval(typing);
  typing = undefined;
  spoken.value = "";
}

function say() {
  if (!root.value) return;
  hush();
  const box = root.value.getBoundingClientRect();
  const text = `* ${line.value}`;
  below.value = box.top < 150;
  position.value = {
    left: `${Math.max(12, Math.min(window.innerWidth - 282, box.left))}px`,
    ...(below.value ? { top: `${box.bottom + 10}px` } : { bottom: `${window.innerHeight - box.top + 10}px` })
  };
  let shown = still.value ? text.length : 1;
  spoken.value = text.slice(0, shown);
  typing = window.setInterval(() => {
    shown++;
    if (shown <= text.length) spoken.value = text.slice(0, shown);
    else if (shown > text.length + 90) hush();
  }, 34);
}
onUnmounted(hush);
</script>

<template>
  <component :is="talk ? 'button' : 'span'" ref="root" class="ele" :type="talk ? 'button' : undefined" :aria-label="talk ? t('ele.stateLabel', { state: t(moodNames[pose]) }) : undefined" :aria-hidden="talk ? undefined : 'true'" @click="talk && say()">
    <svg :width="size ?? 56" :height="Math.round(((size ?? 56) * 24) / 28)" viewBox="-1 0 28 24" shape-rendering="crispEdges" aria-hidden="true">
      <path v-for="layer in layers" :key="layer.fill" :d="layer.path" :fill="fills[layer.fill]" />
    </svg>
    <Teleport to="body"><span v-if="spoken" class="ele-line" role="status" :style="position">{{ spoken }}</span></Teleport>
  </component>
</template>

<style scoped>
.ele { display: inline-flex; flex: none; padding: 0; border: 0; background: none; }
button.ele { cursor: pointer; }
.ele svg { display: block; }
.ele-line { position: fixed; z-index: 1200; width: 270px; min-height: 72px; padding: 12px 14px; border: 3px solid #fff; outline: 1px solid #161616; color: #fff; background: #161616; font: 14px/1.5 var(--font-mono); }
</style>
