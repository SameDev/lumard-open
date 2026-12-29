<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { readDecision } from "../../lib/decision.js";
import { nextTick, onUnmounted, reactive, ref, watch } from "vue";
import type { Confirmation } from "@lumard/contracts";
import Ele from "../mascot/Ele.vue";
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
  if (seconds <= 0) return t("confirmations.expired");
  return seconds >= 60 ? t("confirmations.expiresMinutes", { minutes: Math.ceil(seconds / 60) }) : t("confirmations.expiresSeconds", { seconds });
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
    <div ref="panel" class="confirm-modal" role="dialog" aria-modal="true" :aria-label="t('confirmations.title')" tabindex="-1" @keydown="onKeydown">
      <header>
        <Ele :mood="pendingConfirmations.length ? 'alert' : 'happy'" :size="34" />
        <div>
          <h2>{{ t("confirmations.title") }}</h2>
          <p>{{ t("confirmations.intro") }}</p>
        </div>
        <span v-if="pendingConfirmations.length" class="confirm-count">{{ pendingConfirmations.length }}</span>
        <button type="button" class="confirm-close" :aria-label="t('common.close')" :title="t('common.closeEsc')" @click="emit('close')"><i class="icon-[lucide--x]" /></button>
      </header>

      <p v-if="pageError" class="confirm-error" role="alert">{{ pageError }}</p>

      <ul v-if="pendingConfirmations.length" class="confirm-list">
        <li v-for="item in pendingConfirmations" :key="item.id" class="confirm-item" :class="item.risk">
          <div class="confirm-meta">
            <span :class="['risk-tag', item.risk]">{{ item.risk === "write" ? t("capabilities.write") : t("capabilities.dangerous") }}</span>
            <code>{{ item.toolName }}</code>
            <time class="confirm-expiry">{{ remaining(item) }}</time>
          </div>
          <h3>{{ readDecision(item.description, item.toolName).title }}</h3>
          <p v-if="readDecision(item.description, item.toolName).warning" class="confirm-warning">{{ readDecision(item.description, item.toolName).warning }}</p>
          <dl v-if="readDecision(item.description, item.toolName).fields.length"><div v-for="field in readDecision(item.description, item.toolName).fields" :key="field.name"><dt>{{ field.name }}</dt><dd>{{ field.value }}</dd></div></dl>

          <label v-if="item.risk === 'dangerous'" class="confirm-type">
            <span>{{ t("confirmations.typeToConfirm") }} <code>{{ item.toolName }}</code></span>
            <input v-model="typedConfirmText[item.id]" :placeholder="item.toolName" autocomplete="off" spellcheck="false" @keydown.enter.prevent="confirmItem(item)" />
          </label>

          <div class="confirm-actions">
            <button type="button" class="action-secondary" @click="emit('reject', item.id)">{{ t("common.reject") }}</button>
            <button type="button" class="action-primary" :disabled="!canConfirm(item)" @click="confirmItem(item)">{{ t("common.approve") }}</button>
          </div>
        </li>
      </ul>

      <div v-else class="confirm-empty">
        <Ele mood="happy" :size="56" />
        <strong>{{ t("confirmations.empty") }}</strong>
        <span>{{ t("confirmations.emptyHint") }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.confirm-backdrop { position: fixed; z-index: 90; inset: 0; display: grid; place-items: center; padding: 24px; background: var(--scrim); }
.confirm-modal { display: grid; grid-template-rows: auto auto minmax(0, 1fr); width: min(620px, 100%); max-height: min(84vh, 780px); padding: 26px; overflow: hidden; border: 1px solid var(--hairline-strong); border-radius: var(--r-md); outline: none; background: var(--bg); box-shadow: 0 16px 48px rgb(0 0 0 / .22); animation: modal-in .18s var(--ease) backwards; }
header { display: flex; align-items: flex-start; gap: 12px; padding-bottom: 14px; border-bottom: 1px solid var(--text); }
header > i { display: none; }
header > div { flex: 1; min-width: 0; }
h2 { margin: 0; font-size: 22px; font-weight: 600; letter-spacing: -.02em; }
header p { margin: 2px 0 0; color: var(--text-dim); }
.confirm-count { min-width: 24px; padding: 1px 7px; border-radius: var(--r-xs); color: var(--turn-ink); background: var(--turn); font-weight: 500; text-align: center; }
.confirm-close { display: grid; place-items: center; width: 32px; height: 32px; margin: -4px -6px 0 0; border-radius: var(--r-xs); color: var(--text-dim); background: none; }
.confirm-close:hover { color: var(--text); background: var(--surface-1); }
.confirm-error { margin: 12px 0 0; color: var(--danger); }
.confirm-list { margin: 0; padding: 0; overflow-y: auto; list-style: none; }
.confirm-item { display: grid; gap: 12px; padding: 20px 0; border-bottom: 1px solid var(--rule); }
.confirm-item:last-child { border-bottom: 0; padding-bottom: 4px; }
.confirm-meta { display: flex; align-items: baseline; gap: 12px; }
.confirm-meta code { color: var(--text-dim); font: 14px var(--font-mono); overflow-wrap: anywhere; }
.confirm-expiry { margin-left: auto; color: var(--text-dim); font-size: 14px; }
h3 { margin: 0; font-size: 20px; font-weight: 600; line-height: 1.25; letter-spacing: -.015em; overflow-wrap: anywhere; }
.confirm-warning { margin: 0; color: var(--warn); }
dl { display: grid; grid-template-columns: minmax(80px, max-content) minmax(0, 1fr); gap: 4px 20px; max-height: 220px; margin: 0; overflow: auto; }
dl div { display: contents; }
dt { color: var(--text-dim); }
dd { margin: 0; font: 14px/1.55 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.confirm-type { display: grid; gap: 6px; }
.confirm-type code { color: var(--text); font: 500 14px var(--font-mono); }
.confirm-actions { display: flex; justify-content: flex-end; gap: 10px; }
.confirm-empty { display: grid; justify-items: start; gap: 4px; padding: 26px 0 6px; color: var(--text-dim); }
.confirm-empty strong { margin-top: 8px; color: var(--text); font-size: 20px; font-weight: 600; letter-spacing: -.015em; }
@media (prefers-reduced-motion: reduce) { .confirm-modal { animation: none; } }
</style>
