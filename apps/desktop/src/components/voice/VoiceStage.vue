<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { VoicePanel } from "@lumard/contracts";
import type { VoiceStageName } from "../../lib/voiceStage.js";
import { levelHistorySize } from "../../composables/useEarState.js";
import AsciiLevel from "./AsciiLevel.vue";
import Ele from "../mascot/Ele.vue";

const props = defineProps<{
  stage: VoiceStageName;
  label: string;
  caption: string;
  hint: string;
  levels: number[];
  panel: VoicePanel | null;
  earOnline: boolean;
  canMute: boolean;
}>();
const emit = defineEmits<{ close: []; mute: []; interrupt: [] }>();

const root = ref<HTMLDivElement | null>(null);
const lastLevel = computed(() => props.levels.at(-1) ?? 0);
const hasLevels = computed(() => props.levels.length > 0 && (props.stage === "listening" || props.stage === "speaking"));
const readout = computed(() => (hasLevels.value ? lastLevel.value.toFixed(2) : "—"));
const channel = computed(() => (props.stage === "speaking" ? t("voice.output") : props.stage === "listening" ? t("voice.input") : t("voice.noAudio")));

function onKey(event: KeyboardEvent) {
  if (event.key === "Escape") emit("close");
}

onMounted(() => {
  window.addEventListener("keydown", onKey);
  root.value?.focus();
});
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<template>
  <div ref="root" class="stage band" :class="stage" tabindex="-1" role="dialog" aria-modal="true" :aria-label="t('voice.stageLabel')">
    <button v-if="canMute" class="stage-icon stage-mic" type="button" :class="{ active: stage === 'muted' }" :disabled="!earOnline" :aria-pressed="stage === 'muted'" :aria-label="stage === 'muted' ? t('voice.unmute') : t('voice.mute')" @click="emit('mute')"><i :class="stage === 'muted' ? 'icon-[lucide--mic-off]' : 'icon-[lucide--mic]'" /></button>
    <button class="stage-icon stage-close" type="button" :aria-label="t('voice.closeStage')" :title="t('common.closeEsc')" @click="emit('close')"><i class="icon-[lucide--x]" /></button>

    <dl class="readout" aria-hidden="true">
      <div><dt>{{ t("voice.channel") }}</dt><dd>{{ channel }}</dd></div>
      <div><dt>{{ t("voice.level") }}</dt><dd>{{ readout }}</dd></div>
      <div><dt>{{ t("voice.ear") }}</dt><dd>{{ earOnline ? t("voice.on") : t("voice.off") }}</dd></div>
    </dl>

    <div class="stage-center">
      <div class="stage-mask" role="button" tabindex="0" :aria-label="stage === 'listening' ? t('voice.talkToLumard') : t('voice.interruptLumard')" @click="emit('interrupt')" @keydown.enter="emit('interrupt')" @keydown.space.prevent="emit('interrupt')">
        <Ele :mood="stage" :size="224" />
      </div>
      <h2 class="stage-label">{{ label }}</h2>
      <AsciiLevel :levels="levels" :columns="levelHistorySize" :rows="5" :live="hasLevels" :label="hasLevels ? t('voice.realLevel') : t('voice.noAudioCaptured')" />
      <p class="stage-caption" role="status">{{ caption }}</p>
    </div>
    <aside v-if="panel" class="stage-panel" :aria-label="t('voice.panel')">
      <h3>{{ panel.title }}</h3>
      <dl>
        <div v-for="(item, index) in panel.items" :key="index"><dt>{{ item.label }}</dt><dd>{{ item.value }}</dd></div>
      </dl>
    </aside>
    <p class="stage-hint">{{ hint }}</p>
  </div>
</template>

<style scoped>
.stage { position: fixed; inset: 0; z-index: 60; display: grid; grid-template-rows: 1fr auto; padding: 24px 40px 28px; outline: none; animation: stage-in .2s var(--ease); }
.stage-icon { position: absolute; top: 24px; z-index: 1; display: grid; place-items: center; width: 44px; height: 44px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: none; font-size: 17px; }
.stage-close { right: 40px; }
.stage-mic { right: 94px; }
.stage-icon:hover:not(:disabled) { border-color: var(--text); }
.stage-icon:disabled { color: var(--text-faint); cursor: default; }
.stage-mic.active { color: var(--bg); background: var(--text); }
.readout { position: absolute; top: 28px; left: 40px; display: grid; gap: 2px; margin: 0; }
.readout div { display: flex; gap: 14px; }
.readout dt { width: 64px; color: var(--text-dim); }
.readout dd { margin: 0; font-variant-numeric: tabular-nums; }
.stage-center { display: grid; align-content: center; justify-items: center; gap: 18px; min-width: 0; }
.stage-mask { padding: 12px; border-radius: var(--r-md); cursor: pointer; }
.stage-label { margin: 0; font-size: clamp(32px, 5vw, 56px); font-weight: 600; line-height: 1.06; letter-spacing: -.035em; text-align: center; text-wrap: balance; }
.stage-caption { min-height: 3em; max-width: 60ch; margin: 0; color: var(--text-dim); font-size: 17px; text-align: center; text-wrap: pretty; }
.stage-panel { position: absolute; right: 40px; bottom: 72px; width: min(380px, 40vw); padding-top: 10px; border-top: 1px solid var(--text); }
.stage-panel h3 { margin: 0 0 10px; font-size: 17px; font-weight: 600; }
.stage-panel dl { display: grid; gap: 6px; margin: 0; }
.stage-panel dl div { display: flex; gap: 14px; }
.stage-panel dt { flex: none; width: 96px; color: var(--text-dim); }
.stage-panel dd { margin: 0; overflow-wrap: anywhere; }
.stage-hint { margin: 0; color: var(--text-dim); text-align: center; }
@keyframes stage-in { from { opacity: 0; } }
@media (max-width: 700px) { .stage { padding: 20px 16px; } .readout { top: 80px; left: 16px; } .stage-close { right: 16px; } .stage-mic { right: 70px; } .stage-panel { position: static; width: 100%; } }
@media (prefers-reduced-motion: reduce) { .stage { animation: none; } }
</style>
