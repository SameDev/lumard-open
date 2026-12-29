<script setup lang="ts">
import { t } from "../i18n/index.js";
import type { Confirmation } from "@lumard/contracts";
import { readDecision } from "../lib/decision.js";
import type { HudTerminal } from "../composables/useTerminalHud.js";

defineProps<{ pending: Confirmation[]; agents: HudTerminal[] }>();
const emit = defineEmits<{ confirm: [id: string]; reject: [id: string]; openApp: [] }>();

function decisionLine(item: Confirmation): string {
  const { title, warning, fields } = readDecision(item.description, item.toolName);
  return [warning, title, fields.map((field) => `${field.name}: ${field.value}`).join(", "), `(${item.toolName})`].filter(Boolean).join(" ");
}

function agentState(item: HudTerminal): { label: string; tone: string } {
  if (item.running) return { label: t("hud.working"), tone: "live" };
  return item.exitCode === 0 ? { label: t("hud.done"), tone: "ok" } : { label: t("common.failed"), tone: "fail" };
}
</script>

<template>
  <div v-if="pending.length || agents.length" class="widget-dock">
    <section v-for="item in pending.slice(0, 2)" :key="item.id" class="dock-confirm">
      <p>{{ decisionLine(item) }}</p>
      <div v-if="item.risk === 'dangerous'" class="dock-actions">
        <small>{{ t("widget.confirmInApp") }}</small>
        <button type="button" @click="emit('openApp')">{{ t("common.open") }}</button>
        <button type="button" @click="emit('reject', item.id)">{{ t("common.reject") }}</button>
      </div>
      <div v-else class="dock-actions">
        <button type="button" @click="emit('reject', item.id)">{{ t("common.reject") }}</button>
        <button type="button" class="dock-go" @click="emit('confirm', item.id)">{{ t("common.approve") }}</button>
      </div>
    </section>
    <p v-if="pending.length > 2" class="dock-more">{{ t("widget.moreWaiting", { count: pending.length - 2 }) }}</p>
    <div v-for="agent in agents" :key="agent.id" class="dock-agent">
      <span class="dock-dot" :class="`dock-${agentState(agent).tone}`" aria-hidden="true" />
      <strong>{{ agent.title }}</strong>
      <small :class="`dock-${agentState(agent).tone}`">{{ agentState(agent).label }}</small>
    </div>
  </div>
</template>

<style scoped>
.widget-dock { display: grid; border-bottom: 1px solid var(--hairline); }
.dock-confirm { display: grid; gap: 10px; padding: 12px 14px; color: var(--turn-ink); background: var(--turn); }
.dock-confirm + .dock-confirm { border-top: 1px solid var(--turn-ink); }
.dock-confirm p { display: -webkit-box; margin: 0; overflow: hidden; font-weight: 500; line-height: 1.35; overflow-wrap: anywhere; -webkit-box-orient: vertical; -webkit-line-clamp: 4; }
.dock-actions { display: flex; align-items: center; justify-content: flex-end; gap: 8px; }
.dock-actions small { flex: 1; font-size: 14px; }
.dock-actions button { min-height: 32px; padding: 0 12px; border: 1px solid var(--turn-ink); border-radius: var(--r-xs); color: inherit; background: none; font-weight: 500; }
.dock-actions .dock-go { color: #fff; background: var(--turn-ink); }
.dock-confirm :focus-visible { outline-color: var(--turn-ink); }
.dock-more { margin: 0; padding: 8px 14px; color: var(--text-dim); }
.dock-agent { display: flex; align-items: center; gap: 9px; min-width: 0; padding: 8px 14px; }
.dock-agent + .dock-agent { border-top: 1px solid var(--rule); }
.dock-agent strong { flex: 1; min-width: 0; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.dock-agent small { font-size: 14px; }
.dock-dot { width: 8px; height: 8px; flex: none; border-radius: 50%; background: currentColor; }
.dock-ok { color: var(--ok); }
.dock-fail { color: var(--danger); }
</style>
