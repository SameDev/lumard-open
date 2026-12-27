<script setup lang="ts">
import type { Confirmation } from "@lumard/contracts";
import EnaMask from "./voice/EnaMask.vue";
import type { HudTerminal } from "../composables/useTerminalHud.js";

defineProps<{ pending: Confirmation[]; agents: HudTerminal[] }>();
const emit = defineEmits<{ confirm: [id: string]; reject: [id: string]; openApp: [] }>();

function agentState(item: HudTerminal): { label: string; tone: string } {
  if (item.running) return { label: "trabalhando", tone: "live" };
  return item.exitCode === 0 ? { label: "concluído", tone: "ok" } : { label: "falhou", tone: "fail" };
}
</script>

<template>
  <div v-if="pending.length || agents.length" class="widget-dock">
    <section v-for="item in pending.slice(0, 2)" :key="item.id" class="dock-confirm">
      <p><EnaMask stage="alert" :size="22" :look="false" /> {{ item.description }}</p>
      <div v-if="item.risk === 'dangerous'" class="dock-actions">
        <small>Ação sensível: confirme no app.</small>
        <button type="button" @click="emit('openApp')">Abrir</button>
        <button type="button" @click="emit('reject', item.id)">Rejeitar</button>
      </div>
      <div v-else class="dock-actions">
        <button type="button" @click="emit('reject', item.id)">Rejeitar</button>
        <button type="button" class="dock-go" @click="emit('confirm', item.id)">Confirmar</button>
      </div>
    </section>
    <p v-if="pending.length > 2" class="dock-more">+ {{ pending.length - 2 }} aguardando no app</p>
    <div v-for="agent in agents" :key="agent.id" class="dock-agent">
      <span class="dock-dot" :class="`dock-${agentState(agent).tone}`" aria-hidden="true" />
      <strong>{{ agent.title }}</strong>
      <small :class="`dock-${agentState(agent).tone}`">{{ agentState(agent).label }}</small>
    </div>
  </div>
</template>

<style scoped>
.widget-dock { display: grid; gap: 6px; padding: 8px 10px; border-bottom: 1px solid var(--hairline); background: var(--surface-1); }
.dock-confirm { display: grid; gap: 6px; padding: 8px 9px; border: 1px solid #5a3a14; border-radius: var(--r-xs); background: #1a1209; }
.dock-confirm p { margin: 0; color: #e8d6b8; font-size: 11px; line-height: 1.4; }
.dock-confirm svg { float: left; margin: 0 8px 2px 0; }
.dock-actions { display: flex; align-items: center; justify-content: flex-end; gap: 6px; }
.dock-actions small { flex: 1; color: var(--text-dim); font-size: 10.5px; }
.dock-actions button { padding: 4px 9px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text-dim); background: transparent; cursor: pointer; font-size: 11px; }
.dock-actions button:hover { color: var(--text); border-color: var(--text-dim); }
.dock-actions .dock-go { border-color: var(--accent-dim); color: var(--accent-soft); background: #1a0f09; }
.dock-more { margin: 0; color: var(--text-faint); font-family: var(--font-mono); font-size: 10.5px; }
.dock-agent { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 11px; }
.dock-agent strong { flex: 1; min-width: 0; overflow: hidden; color: var(--text); font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }
.dock-agent small { font-family: var(--font-mono); font-size: 10px; text-transform: uppercase; }
.dock-dot { width: 6px; height: 6px; flex: none; border-radius: 50%; background: var(--text-faint); }
.dock-live { color: var(--accent-soft); }
.dock-ok { color: #8fc58a; }
.dock-fail { color: #e06c6c; }
.dock-dot.dock-live { background: var(--accent); animation: dock-pulse 1.2s ease-in-out infinite; }
.dock-dot.dock-ok { background: #8fc58a; }
.dock-dot.dock-fail { background: #e06c6c; }
@keyframes dock-pulse { 50% { opacity: .35; } }
@media (prefers-reduced-motion: reduce) { .dock-dot.dock-live { animation: none; } }
</style>
