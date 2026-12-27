<script setup lang="ts">
import { nextTick, onUnmounted, reactive, ref, watch } from "vue";
import type { Confirmation } from "@lumard/contracts";
import EnaMask from "../voice/EnaMask.vue";
import { pageError } from "../../lib/pageError.js";

const props = defineProps<{ open: boolean; pendingConfirmations: Confirmation[] }>();
const emit = defineEmits<{ close: []; confirm: [id: string, confirmText?: string]; reject: [id: string] }>();

// Dangerous confirmations need the tool name typed back before "Confirmar"
// enables — a client-side mirror of the server's own check, which is the
// one that actually matters; this just keeps a wrong guess from round-tripping.
const typedConfirmText = reactive<Record<string, string>>({});
const now = ref(Date.now());
const panel = ref<HTMLElement | null>(null);
let ticker: number | undefined;

function canConfirm(item: Confirmation): boolean {
  if (item.risk !== "dangerous") return true;
  return (typedConfirmText[item.id] ?? "").trim().toLowerCase() === item.toolName.toLowerCase();
}

function confirmItem(item: Confirmation) {
  if (!canConfirm(item)) return;
  emit("confirm", item.id, item.risk === "dangerous" ? typedConfirmText[item.id] : undefined);
  delete typedConfirmText[item.id];
}

function remaining(item: Confirmation): string {
  const seconds = Math.max(0, Math.floor((new Date(item.expiresAt).getTime() - now.value) / 1000));
  if (seconds <= 0) return "expirou";
  return seconds >= 60 ? `expira em ${Math.ceil(seconds / 60)} min` : `expira em ${seconds}s`;
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") emit("close");
}

watch(() => props.open, async (open) => {
  window.clearInterval(ticker);
  if (!open) return;
  now.value = Date.now();
  ticker = window.setInterval(() => { now.value = Date.now(); }, 1_000);
  await nextTick();
  (panel.value?.querySelector<HTMLInputElement>("input") ?? panel.value)?.focus();
});

onUnmounted(() => window.clearInterval(ticker));
</script>

<template>
  <div v-if="open" class="confirm-backdrop" @click.self="emit('close')">
    <div ref="panel" class="confirm-modal" role="dialog" aria-modal="true" aria-label="Confirmações" tabindex="-1" @keydown="onKeydown">
      <header>
        <EnaMask :stage="pendingConfirmations.length ? 'alert' : 'happy'" :size="34" />
        <div>
          <h2>Confirmações</h2>
          <p>Estas ações ainda não foram executadas. Confira os detalhes antes de confirmar.</p>
        </div>
        <span v-if="pendingConfirmations.length" class="confirm-count">{{ pendingConfirmations.length }}</span>
        <button type="button" class="confirm-close" aria-label="Fechar" title="Fechar (Esc)" @click="emit('close')"><i class="fa-solid fa-xmark" /></button>
      </header>

      <p v-if="pageError" class="confirm-error" role="alert">{{ pageError }}</p>

      <ul v-if="pendingConfirmations.length" class="confirm-list">
        <li v-for="item in pendingConfirmations" :key="item.id" class="confirm-item" :class="item.risk">
          <div class="confirm-meta">
            <span class="confirm-risk">{{ item.risk === "write" ? "Escrita" : "Ação sensível" }}</span>
            <code>{{ item.toolName }}</code>
            <time class="confirm-expiry">{{ remaining(item) }}</time>
          </div>
          <p class="confirm-description">{{ item.description }}</p>

          <label v-if="item.risk === 'dangerous'" class="confirm-type">
            <span>Para confirmar, digite <code>{{ item.toolName }}</code></span>
            <input v-model="typedConfirmText[item.id]" :placeholder="item.toolName" autocomplete="off" spellcheck="false" @keydown.enter.prevent="confirmItem(item)" />
          </label>

          <div class="confirm-actions">
            <button type="button" class="confirm-reject" @click="emit('reject', item.id)">Rejeitar</button>
            <button type="button" class="confirm-go" :class="{ danger: item.risk === 'dangerous' }" :disabled="!canConfirm(item)" @click="confirmItem(item)">Confirmar</button>
          </div>
        </li>
      </ul>

      <div v-else class="confirm-empty">
        <EnaMask stage="happy" :size="56" />
        <strong>Nada pendente</strong>
        <span>As ações de escrita aparecem aqui antes de alterar qualquer coisa.</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.confirm-backdrop { position: fixed; z-index: 90; inset: 0; display: grid; place-items: center; padding: 24px; background: rgba(3, 4, 5, .72); backdrop-filter: blur(3px); }
.confirm-modal { display: grid; width: min(560px, 100%); max-height: min(78vh, 720px); grid-template-rows: auto auto minmax(0, 1fr); gap: 14px; padding: 20px; overflow: hidden; border: 1px solid var(--hairline-strong); border-radius: var(--r-md); outline: none; background: var(--surface-2); box-shadow: 0 24px 70px rgba(0, 0, 0, .55); animation: confirm-in .16s var(--ease) backwards; }
header { display: flex; align-items: center; gap: 12px; }
header > i { color: var(--accent-soft); font-size: 16px; }
header > div { flex: 1; min-width: 0; }
h2 { margin: 0; color: var(--text); font-size: 17px; font-weight: 500; }
header p { margin: 2px 0 0; color: var(--text-faint); font-size: 12px; }
.confirm-count { display: grid; min-width: 22px; height: 22px; padding: 0 6px; place-items: center; border-radius: 11px; color: #fff; background: var(--accent); font-family: var(--font-mono); font-size: 11px; }
.confirm-close { display: grid; width: 28px; height: 28px; place-items: center; border: none; border-radius: var(--r-xs); color: var(--text-faint); background: transparent; cursor: pointer; }
.confirm-close:hover { color: var(--text); background: var(--surface-1); }
.confirm-error { margin: 0; color: var(--danger); font-size: 12px; }
.confirm-list { display: grid; align-content: start; gap: 10px; margin: 0; padding: 0; overflow-y: auto; list-style: none; }
.confirm-item { display: grid; gap: 10px; padding: 14px 14px 12px 16px; border: 1px solid var(--hairline); border-left: 3px solid var(--warn); border-radius: var(--r-sm); background: var(--surface-1); }
.confirm-item.dangerous { border-left-color: var(--danger); }
.confirm-meta { display: flex; align-items: center; gap: 10px; font-size: 11px; }
.confirm-risk { padding: 2px 7px; border: 1px solid #4a3a1f; border-radius: var(--r-xs); color: var(--warn); font-family: var(--font-mono); letter-spacing: .06em; text-transform: uppercase; }
.dangerous .confirm-risk { border-color: #4a2a24; color: var(--danger); }
.confirm-meta code { flex: 1; min-width: 0; overflow: hidden; color: var(--text-dim); font-family: var(--font-mono); text-overflow: ellipsis; white-space: nowrap; }
.confirm-expiry { color: var(--text-faint); font-family: var(--font-mono); white-space: nowrap; }
.confirm-description { margin: 0; color: var(--text); font-size: 14px; line-height: 1.5; overflow-wrap: anywhere; }
.confirm-type { display: grid; gap: 6px; color: var(--text-dim); font-size: 12px; }
.confirm-type code { padding: 1px 5px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-0); font-family: var(--font-mono); }
.confirm-type input { width: 100%; padding: 9px 10px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); outline: none; color: var(--text); background: var(--surface-0); font: 13px var(--font-mono); }
.confirm-type input:focus { border-color: var(--accent-dim); }
.confirm-actions { display: flex; justify-content: flex-end; gap: 8px; }
.confirm-actions button { padding: 8px 16px; border-radius: var(--r-xs); cursor: pointer; font-size: 12px; transition: border-color .12s var(--ease), background .12s var(--ease), opacity .12s var(--ease); }
.confirm-reject { border: 1px solid var(--hairline-strong); color: var(--text-dim); background: transparent; }
.confirm-reject:hover { color: var(--text); border-color: var(--text-faint); }
.confirm-go { border: 1px solid var(--accent); color: #fff; background: var(--accent); }
.confirm-go:hover:not(:disabled) { filter: brightness(1.1); }
.confirm-go.danger { border-color: var(--danger); background: var(--danger); }
.confirm-go:disabled { border-color: var(--hairline-strong); color: var(--text-faint); background: transparent; cursor: not-allowed; }
.confirm-empty { display: grid; justify-items: center; gap: 6px; padding: 28px 12px 22px; color: var(--text-faint); font-size: 12px; text-align: center; }
.confirm-empty i { color: var(--ok); font-size: 22px; }
.confirm-empty strong { color: var(--text); font-size: 14px; font-weight: 500; }
@keyframes confirm-in { from { opacity: 0; transform: translateY(8px) scale(.985); } }
@media (prefers-reduced-motion: reduce) { .confirm-modal { animation: none; } }
</style>
