<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { VoicePanel } from "@lumard/contracts";
import type { VoiceStageName } from "../../lib/voiceStage.js";
import { levelHistorySize } from "../../composables/useEarState.js";
import AsciiLevel from "./AsciiLevel.vue";
import EnaMask from "./EnaMask.vue";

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
const readout = computed(() => (hasLevels.value ? lastLevel.value.toFixed(2) : "--"));
const channel = computed(() => (props.stage === "speaking" ? "SAÍDA" : props.stage === "listening" ? "ENTRADA" : "SEM ÁUDIO"));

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
  <div ref="root" class="stage" :class="stage" tabindex="-1" role="dialog" aria-modal="true" aria-label="Voz do Lumard em tela cheia">
    <i class="scan" /><i class="corner tl" /><i class="corner tr" /><i class="corner bl" /><i class="corner br" />
    <button v-if="canMute" class="stage-icon stage-mic" type="button" :class="{ active: stage === 'muted' }" :disabled="!earOnline" :aria-pressed="stage === 'muted'" :aria-label="stage === 'muted' ? 'Reativar microfone' : 'Mutar microfone'" @click="emit('mute')"><i class="fa-solid" :class="stage === 'muted' ? 'fa-microphone-slash' : 'fa-microphone'" /></button>
    <button class="stage-icon stage-close" type="button" aria-label="Fechar tela de voz" title="Fechar (Esc)" @click="emit('close')"><i class="fa-solid fa-xmark" /></button>

    <dl class="readout" aria-hidden="true">
      <div><dt>EST</dt><dd>{{ stage.toUpperCase() }}</dd></div>
      <div><dt>CANAL</dt><dd>{{ channel }}</dd></div>
      <div><dt>NÍVEL</dt><dd>{{ readout }}</dd></div>
      <div><dt>OUVIDO</dt><dd>{{ earOnline ? "ONLINE" : "OFFLINE" }}</dd></div>
    </dl>

    <div class="stage-center">
      <div class="stage-mask" role="button" tabindex="0" :aria-label="stage === 'listening' ? 'Falar com o Lumard' : 'Interromper Lumard'" @click="emit('interrupt')" @keydown.enter="emit('interrupt')" @keydown.space.prevent="emit('interrupt')">
        <EnaMask :stage="stage" :level="lastLevel" :size="280" />
      </div>
      <h2 class="stage-label">{{ label }}</h2>
      <AsciiLevel :levels="levels" :columns="levelHistorySize" :rows="5" :live="hasLevels" :label="hasLevels ? 'Nível de áudio real' : 'Sem áudio sendo captado'" />
      <p class="stage-caption" role="status">{{ caption }}</p>
    </div>
    <aside v-if="panel" class="stage-panel" aria-label="Painel do Lumard">
      <h3>{{ panel.title }}</h3>
      <dl>
        <div v-for="(item, index) in panel.items" :key="index"><dt>{{ item.label }}</dt><dd>{{ item.value }}</dd></div>
      </dl>
    </aside>
    <p class="stage-hint">{{ hint }}</p>
  </div>
</template>

<style scoped>
.stage {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: grid;
  grid-template-rows: 1fr auto;
  padding: 24px 40px 28px;
  outline: none;
  background:
    linear-gradient(var(--rule) 1px, transparent 1px),
    linear-gradient(90deg, var(--rule) 1px, transparent 1px),
    linear-gradient(rgba(112, 106, 103, 0.07) 1px, transparent 1px),
    linear-gradient(90deg, rgba(112, 106, 103, 0.07) 1px, transparent 1px),
    var(--bg);
  background-size: 88px 88px, 88px 88px, 22px 22px, 22px 22px, auto;
  animation: stage-in 0.25s var(--ease);
}

.scan {
  position: absolute;
  inset: 0 0 auto;
  height: 120px;
  background: linear-gradient(transparent, rgba(112, 106, 103, 0.1) 70%, rgba(112, 106, 103, 0.22) 99%, transparent);
  pointer-events: none;
  animation: stage-scan 7s linear infinite;
}

.corner {
  position: absolute;
  width: 22px;
  height: 22px;
  border: 0 solid var(--stone);
}
.corner.tl { top: 14px; left: 14px; border-width: 1.5px 0 0 1.5px; }
.corner.tr { top: 14px; right: 14px; border-width: 1.5px 1.5px 0 0; }
.corner.bl { bottom: 14px; left: 14px; border-width: 0 0 1.5px 1.5px; }
.corner.br { bottom: 14px; right: 14px; border-width: 0 1.5px 1.5px 0; }

.stage-icon {
  position: absolute;
  top: 32px;
  display: grid;
  width: 38px;
  height: 38px;
  place-items: center;
  border: 1px solid var(--hairline-strong);
  border-radius: 50%;
  color: var(--text-dim);
  background: transparent;
  cursor: pointer;
  font-size: 14px;
}
.stage-close { right: 40px; }
.stage-mic { right: 90px; }
.stage-icon:hover:not(:disabled) { border-color: var(--text-dim); color: var(--text); }
.stage-icon:disabled { opacity: 0.4; cursor: default; }
.stage-mic.active { border-color: var(--text); color: var(--text); }

.readout {
  position: absolute;
  top: 36px;
  left: 44px;
  display: grid;
  gap: 4px;
  margin: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.1em;
}
.readout div { display: flex; gap: 14px; }
.readout dt { width: 52px; color: var(--text-faint); }
.readout dd { margin: 0; color: var(--text-dim); font-variant-numeric: tabular-nums; }

.stage-center {
  display: grid;
  align-content: center;
  justify-items: center;
  gap: 16px;
}

.stage-mask { padding: 12px; cursor: pointer; border-radius: var(--r-md); animation: mask-float 5s ease-in-out infinite; }

@keyframes mask-float { 50% { transform: translateY(-6px); } }

.stage-label {
  margin: 0;
  font-family: var(--font-display);
  font-size: clamp(32px, 5vw, 56px);
  font-weight: 300;
  letter-spacing: -0.035em;
}

.stage-caption {
  min-height: 3em;
  max-width: 70ch;
  margin: 0;
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 14px;
  line-height: 1.5;
  text-align: center;
}

.stage-panel {
  position: absolute;
  right: 44px;
  bottom: 72px;
  width: min(380px, 40vw);
  padding: 14px 16px;
  border: 1px solid var(--hairline-strong);
  background: var(--bg);
  animation: stage-in 0.25s var(--ease);
}
.stage-panel h3 {
  margin: 0 0 10px;
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 400;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}
.stage-panel dl { display: grid; gap: 6px; margin: 0; }
.stage-panel dl div { display: flex; gap: 14px; }
.stage-panel dt { flex: none; width: 96px; color: var(--text-faint); font-family: var(--font-mono); font-size: 12px; }
.stage-panel dd { margin: 0; color: var(--text); font-size: 13px; line-height: 1.4; overflow-wrap: anywhere; }

.stage-hint {
  margin: 0;
  color: var(--text-faint);
  font-size: 12px;
  text-align: center;
}

@keyframes stage-scan { from { transform: translateY(-120px); } to { transform: translateY(100vh); } }

@keyframes stage-in { from { opacity: 0; } to { opacity: 1; } }

@media (prefers-reduced-motion: reduce) {
  .stage { animation: none; }
}
</style>
