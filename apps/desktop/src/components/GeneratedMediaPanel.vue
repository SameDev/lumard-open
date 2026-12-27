<script setup lang="ts">
import { ref, watch, onBeforeUnmount, onMounted, nextTick } from "vue";
import { generatedMediaListSchema, type GeneratedMedia, type Message } from "@lumard/contracts";
import { coreUrl, headers, request } from "../lib/api.js";
import { useCoreEvents } from "../composables/useCoreEvents.js";
import { mediaSourceMessageId } from "../lib/mediaMessages.js";
import EnaCompanion from "./voice/EnaCompanion.vue";

const props = defineProps<{ sessionId: string; messages: Message[] }>();
const emit = defineEmits<{ "generating-change": [value: boolean] }>();
const items = ref<GeneratedMedia[]>([]);
const urls = ref<Record<string, string>>({});
const error = ref("");
const busy = ref(false);
const clock = ref(Date.now());
const IMAGE_REQUEST_TIMEOUT_MS = 4 * 60 * 1000;
let version = 0;
let pollTimer: number | undefined;
let generationPollTimer: number | undefined;
let generationInFlight = false;
let generationStartedAt = 0;
function stopGenerationPoll() {
  if (generationPollTimer !== undefined) window.clearInterval(generationPollTimer);
  generationPollTimer = undefined;
}
function publishGenerating(items: GeneratedMedia[]) {
  const toolActive = generationInFlight && clock.value - generationStartedAt < IMAGE_REQUEST_TIMEOUT_MS;
  emit("generating-change", toolActive || items.some((item) => item.status === "pending" && !imageTimedOut(item)));
}
function imageTimedOut(item: GeneratedMedia) {
  return item.kind === "image" && item.status === "pending" && clock.value - Date.parse(item.createdAt) >= IMAGE_REQUEST_TIMEOUT_MS;
}
const targets = ref<Record<string, HTMLElement>>({});
watch([() => props.messages, items], async () => {
  await nextTick();
  const next: Record<string, HTMLElement> = {};
  for (const item of items.value) {
    const messageId = mediaSourceMessageId(item, props.messages);
    const target = messageId ? document.getElementById(`generated-media-slot-${messageId}`) : null;
    if (target) next[item.id] = target;
  }
  targets.value = next;
}, { deep: true, flush: "post", immediate: true });
watch(() => props.messages.map(message => message.id).join(","), () => { void load(); }, { flush: "post" });
function revokeUrls() { Object.values(urls.value).forEach(URL.revokeObjectURL); urls.value = {}; }
async function load() {
  const currentVersion = ++version;
  const sessionId = props.sessionId;
  try {
    const data = generatedMediaListSchema.parse(await request(`/v1/media?sessionId=${encodeURIComponent(sessionId)}`));
    if (currentVersion !== version) return;
    error.value = "";
    items.value = [...data.items].sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt));
    publishGenerating(items.value);
    for (const item of data.items.filter((item) => item.status === "completed" && !urls.value[item.id])) {
      const response = await fetch(`${coreUrl}/v1/media/${encodeURIComponent(item.id)}/content`, { headers: headers.value });
      if (!response.ok) throw new Error("Não foi possível abrir a mídia gerada.");
      const blob = await response.blob();
      if (currentVersion !== version) return;
      urls.value[item.id] = URL.createObjectURL(blob);
    }
  } catch (cause) { if (currentVersion === version) error.value = cause instanceof Error ? cause.message : "Falha ao carregar mídia."; }
}
async function refresh() {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    for (const item of items.value.filter((item) => item.status === "pending" && item.kind === "video")) {
      await request("/v1/tools/media.get_result/execute", { method: "POST", body: JSON.stringify({ sessionId: props.sessionId, input: { id: item.id } }) });
    }
    await load();
  } catch (cause) { error.value = cause instanceof Error ? cause.message : "Falha ao consultar geração."; }
  finally { busy.value = false; }
}
watch(() => props.sessionId, () => { ++version; generationInFlight = false; stopGenerationPoll(); revokeUrls(); items.value = []; error.value = ""; emit("generating-change", false); void load(); }, { immediate: true });
onMounted(() => { pollTimer = window.setInterval(() => { clock.value = Date.now(); void refresh(); }, 5_000); });
const unsubscribe = useCoreEvents().on((event) => {
  if (event.sessionId && event.sessionId !== props.sessionId) return;
  if (event.type === "media.generation.updated") { void load(); return; }
  if (event.type === "tool.started" && event.payload.tool === "media.generate") {
    generationInFlight = true;
    generationStartedAt = Date.now();
    publishGenerating(items.value);
    void load();
    stopGenerationPoll();
    generationPollTimer = window.setInterval(() => {
      clock.value = Date.now();
      if (clock.value - generationStartedAt >= IMAGE_REQUEST_TIMEOUT_MS) {
        generationInFlight = false;
        stopGenerationPoll();
        publishGenerating(items.value);
        void load();
        return;
      }
      void load();
    }, 1000);
    return;
  }
  if (["tool.completed", "tool.failed"].includes(event.type) && ["media.generate", "media.get_result"].includes(String(event.payload.tool))) {
    if (event.payload.tool === "media.generate") { generationInFlight = false; stopGenerationPoll(); }
    void load();
  }
});
onBeforeUnmount(() => { ++version; if (pollTimer !== undefined) window.clearInterval(pollTimer); stopGenerationPoll(); unsubscribe(); revokeUrls(); });
</script>

<template>
  <div id="generated-media-fallback" class="generated-media-slot" />
  <template v-for="item in items" :key="item.id">
    <Teleport :to="targets[item.id] ?? '#generated-media-fallback'">
      <div class="generated-media-inline">
        <div class="generated-media-content">
          <small>{{ item.model }}</small>
          <div v-if="item.status === 'pending'" class="media-skeleton" :class="{ 'media-skeleton-stalled': imageTimedOut(item) }" role="status" :aria-label="`${item.kind === 'image' ? 'Imagem' : item.kind === 'audio' ? 'Áudio' : 'Vídeo'} em geração`">
            <span class="media-skeleton-glow" />
            <span v-if="imageTimedOut(item)" class="media-timeout" role="alert">A geração não respondeu em 4 minutos. Não foi reenviada para evitar uma cobrança duplicada.<button type="button" :disabled="busy" @click="refresh">{{ busy ? "Atualizando…" : "Atualizar estado" }}</button></span>
            <span v-else-if="item.kind === 'image'" class="media-painter" aria-hidden="true">
              <EnaCompanion :base="'working'" :size="66" :reactive="false" :bubble="false" />
              <svg class="media-painter-hat" viewBox="0 0 52 34"><path class="beret-crown" d="M4 23C5 14 14 6 26 5c11-1 20 5 22 15-5 5-14 8-24 8-9 0-16-2-20-5Z"/><path class="beret-brim" d="M3 22c10 5 30 5 45-2l1 5c-13 8-34 7-47 1Z"/><path class="beret-seam" d="M13 16c8-7 20-9 30-3"/><path class="beret-stem" d="M25 5c0-3 2-4 4-3"/></svg>
              <svg class="media-painter-brush" viewBox="0 0 36 36"><path class="brush-handle" d="m5 31 18-18"/><path class="brush-handle-end" d="m4 32 4-1-3-3z"/><path class="brush-ferrule" d="m20 11 6 6"/><path class="brush-ferrule-band" d="m22 9 6 6"/><path class="brush-head" d="m25 14 7-8c1-1 3 0 2 2l-7 9z"/><path class="brush-tip" d="m32 6 2-2"/></svg>
            </span>
            <i v-else class="media-skeleton-mark fa-solid" :class="item.kind === 'audio' ? 'fa-music' : 'fa-film'" aria-hidden="true" />
            <span v-if="!imageTimedOut(item)">Gerando {{ item.kind === 'image' ? 'imagem' : item.kind === 'audio' ? 'áudio' : 'vídeo' }}…</span>
            <span v-if="!imageTimedOut(item)" class="media-skeleton-track"><i /></span>
          </div>
          <p v-else-if="item.status === 'failed'" role="alert">{{ item.error || "A geração falhou." }}</p>
          <template v-else-if="urls[item.id]">
            <figure v-if="item.kind === 'image'" class="generated-image-preview"><img :src="urls[item.id]" alt="Imagem gerada por IA" loading="lazy" /><figcaption>Imagem gerada</figcaption></figure>
            <audio v-else-if="item.kind === 'audio'" :src="urls[item.id]" controls preload="metadata" />
            <video v-else :src="urls[item.id]" controls preload="metadata" />
            <a class="generated-media-download" :href="urls[item.id]" :download="`${item.id}.${item.mimeType === 'image/jpeg' ? 'jpg' : item.mimeType?.split('/')[1] ?? 'bin'}`">Baixar {{ item.kind === 'image' ? 'imagem' : item.kind === 'audio' ? 'áudio' : 'vídeo' }}</a>
          </template>
        </div>
      </div>
    </Teleport>
  </template>
  <p v-if="error" class="generated-media-error" role="alert">{{ error }} <button type="button" :disabled="busy" @click="refresh">{{ busy ? "Consultando…" : "Atualizar" }}</button></p>
</template>

<style scoped>
.generated-media-inline { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; min-width: 0; margin: 10px 0 3px; padding-top: 10px; border-top: 1px solid var(--rule); }
.generated-media-content { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; min-width: 0; width: 100%; }
.generated-media-content > small { color: var(--text-faint); }
img, video { max-width: 100%; max-height: 360px; object-fit: contain; }
.generated-image-preview { display: grid; justify-items: start; gap: 5px; margin: 0; }
.generated-image-preview img { display: block; width: min(100%, 640px); max-height: 560px; border: 1px solid var(--hairline); border-radius: 8px; object-fit: contain; background: var(--surface-0); }
.generated-image-preview figcaption { color: var(--text-faint); font-size: 11px; }
.generated-media-download { color: var(--text-dim); font-size: 12px; }
.generated-media-error { margin: 6px 0; color: var(--danger, #e57373); font-size: 12px; }
.generated-media-error button { margin-left: 8px; color: inherit; text-decoration: underline; }
.media-skeleton { position: relative; display: flex; width: min(100%, 640px); aspect-ratio: 4 / 3; min-height: 280px; box-sizing: border-box; flex-direction: column; align-items: center; justify-content: center; gap: 12px; overflow: hidden; border: 1px solid var(--hairline); border-radius: 8px; color: var(--text-dim); background: var(--surface-1); font-size: 12px; }
.media-timeout { z-index: 1; display: grid; max-width: 320px; justify-items: center; gap: 10px; padding: 14px; border: 1px solid var(--hairline-strong); border-radius: 8px; background: color-mix(in srgb, var(--surface-1) 92%, transparent); text-align: center; line-height: 1.5; }
.media-timeout button { padding: 5px 9px; border: 1px solid var(--hairline-strong); border-radius: 6px; color: var(--text); background: var(--surface-2); cursor: pointer; }
.media-timeout button:disabled { opacity: .6; cursor: wait; }
.media-skeleton-mark { color: var(--text-faint); font-size: 30px; }
.media-skeleton-stalled .media-skeleton-glow { display: none; }
.media-painter { position: relative; display: grid; width: 92px; height: 84px; place-items: center; }
.media-painter :deep(.ena) { --ena-blue: #fff; --ena-yellow: #ffe600; }
.media-painter :deep(.ena-collar-dark) { fill: #fff; }
.media-painter-hat { position: absolute; z-index: 1; top: 0; left: 19px; width: 53px; height: 35px; overflow: visible; filter: drop-shadow(0 2px 2px rgba(0,0,0,.7)); }
.beret-crown { fill: #17191d; stroke: #e4e6eb; stroke-width: 1.1; }
.beret-brim { fill: #292d35; stroke: #e4e6eb; stroke-width: 1.1; stroke-linejoin: round; }
.beret-seam { fill: none; stroke: #626875; stroke-width: 1; stroke-linecap: round; }
.beret-stem { fill: none; stroke: #111318; stroke-width: 2.3; stroke-linecap: round; }
.media-painter-brush { position: absolute; z-index: 2; right: 1px; bottom: 5px; width: 34px; height: 34px; overflow: visible; transform-origin: 5px 31px; animation: media-brush-paint .62s ease-in-out infinite alternate; filter: drop-shadow(0 2px 2px rgba(0,0,0,.7)); }
.brush-handle { fill: none; stroke: #2c5dff; stroke-width: 4.8; stroke-linecap: round; }
.brush-handle-end { fill: #2c5dff; stroke: #fff; stroke-width: .7; stroke-linejoin: round; }
.brush-ferrule { fill: none; stroke: #fff; stroke-width: 4; stroke-linecap: round; }
.brush-ferrule-band { fill: none; stroke: #aebbd8; stroke-width: 1; }
.brush-head { fill: #2c5dff; stroke: #fff; stroke-width: .7; stroke-linejoin: round; }
.brush-tip { fill: none; stroke: #2c5dff; stroke-width: 1.4; stroke-linecap: round; }
.media-skeleton-glow { position: absolute; inset: 0; background: linear-gradient(105deg, transparent 25%, color-mix(in srgb, var(--text) 7%, transparent) 50%, transparent 75%); transform: translateX(-100%); animation: media-skeleton-shimmer 1.5s ease-in-out infinite; }
.media-skeleton-track { width: min(150px, 45%); height: 3px; overflow: hidden; border-radius: 3px; background: var(--hairline); }
.media-skeleton-track i { display: block; width: 38%; height: 100%; border-radius: inherit; background: var(--accent); animation: media-skeleton-progress 1.8s ease-in-out infinite; }
@keyframes media-skeleton-shimmer { to { transform: translateX(100%); } }
@keyframes media-skeleton-progress { from { transform: translateX(-110%); } to { transform: translateX(270%); } }
@keyframes media-brush-paint { from { rotate: -18deg; translate: -1px 1px; } to { rotate: 12deg; translate: 1px -1px; } }
@media (prefers-reduced-motion: reduce) { .media-skeleton-glow, .media-skeleton-track i, .media-painter-brush { animation: none; } .media-skeleton-glow { opacity: .18; transform: none; } .media-skeleton-track i { width: 38%; opacity: .55; transform: none; } }
audio { width: 100%; }
</style>
