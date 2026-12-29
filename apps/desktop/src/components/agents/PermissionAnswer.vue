<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { onUnmounted, ref, watch } from "vue";
import type { AgentPermission } from "@lumard/contracts";
import { request } from "../../lib/api.js";

const props = defineProps<{ pid: number; permission: AgentPermission; disabled?: boolean }>();
const emit = defineEmits<{ answered: [] }>();

/** A request can land under the pointer: the first moment takes no clicks. */
const armMs = 600;
const armed = ref(false);
const confirming = ref(false);
const busy = ref(false);
const error = ref("");
let armTimer: number | undefined;

watch(() => props.permission.id, () => {
  armed.value = false;
  confirming.value = false;
  error.value = "";
  window.clearTimeout(armTimer);
  armTimer = window.setTimeout(() => { armed.value = true; }, armMs);
}, { immediate: true });
onUnmounted(() => window.clearTimeout(armTimer));

async function answer(allow: boolean) {
  if (busy.value || !armed.value) return;
  if (allow && props.permission.careful && !confirming.value) { confirming.value = true; return; }
  busy.value = true;
  error.value = "";
  try {
    await request(`/v1/agent-sessions/${props.pid}/permission`, { method: "POST", body: JSON.stringify({ id: props.permission.id, allow }) });
    emit("answered");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("agents.answerFailed");
  } finally {
    busy.value = false;
    confirming.value = false;
  }
}
</script>

<template>
  <div class="permission">
    <p v-if="permission.blocked">{{ permission.blocked }}</p>
    <template v-else>
      <pre tabindex="0" :aria-label="t('agents.permissionLabel', { tool: permission.tool })">{{ permission.text }}</pre>
      <div class="answers">
        <button type="button" class="action-primary" :disabled="disabled || busy || !armed" @click="answer(true)">{{ confirming ? t("agents.allowAnyway") : t("agents.allow") }}</button>
        <button type="button" class="action-secondary" :disabled="disabled || busy || !armed" @click="answer(false)">{{ t("agents.deny") }}</button>
        <span v-if="error" role="alert">{{ error }}</span>
        <span v-else-if="confirming">{{ t("agents.carefulPrompt") }}</span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.permission { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
pre { max-height: var(--permission-text, 180px); margin: 0; padding: 0 0 0 12px; overflow: auto; border-left: 2px solid var(--turn); color: var(--text); font-family: var(--font-mono); font-size: 14px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
p { margin: 0; color: var(--text-dim); font-size: 14px; line-height: 1.45; }
.answers { display: flex; align-items: center; gap: 10px; min-width: 0; }
.answers button { flex: none; }
.answers span { overflow: hidden; color: var(--turn-text); font-size: 14px; line-height: 1.3; }
button:disabled { cursor: default; opacity: .5; }
</style>
