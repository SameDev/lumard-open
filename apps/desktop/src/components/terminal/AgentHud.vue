<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { appendTerminalChunk } from "../../lib/ansi.js";
import type { HudTerminal } from "../../composables/useTerminalHud.js";
import { useAgentRuns } from "../../composables/useAgentRuns.js";
import { formatElapsed, needsAnswer } from "../../lib/agentReview.js";

const props = defineProps<{ coreUrl: string; token: string; item: HudTerminal }>();
const emit = defineEmits<{ open: []; dismiss: [] }>();

const maxLines = 40;
const lines = ref<string[]>([]);
const connected = ref(false);
const minimized = ref(true);
const body = ref<HTMLElement | null>(null);
const { runs } = useAgentRuns();
const run = computed(() => runs.value.find((candidate) => candidate.terminalId === props.item.id));
const clock = ref(Date.now());
let clockTimer: number | undefined;
const elapsed = computed(() => {
  const started = run.value ? Date.parse(run.value.startedAt) : Number.NaN;
  return Number.isNaN(started) ? "" : formatElapsed(clock.value - started);
});
let socket: WebSocket | undefined;

const lastActivity = computed(() => [...lines.value].reverse().find((line) => line.trim())?.trim() ?? "aguardando saída…");
const state = computed(() => {
  if (run.value && needsAnswer(run.value)) return { label: "pede resposta", tone: "ask" };
  if (props.item.running) return { label: "trabalhando", tone: "live" };
  return props.item.exitCode === 0 ? { label: "concluído", tone: "ok" } : { label: `falhou${props.item.exitCode === null ? "" : ` (${props.item.exitCode})`}`, tone: "fail" };
});

function connect() {
  socket?.close();
  const connection = new WebSocket(`${props.coreUrl.replace(/^http/, "ws")}/v1/terminals/${encodeURIComponent(props.item.id)}/stream`, [`lumard-token.${props.token}`]);
  socket = connection;
  connection.onopen = () => { connected.value = true; };
  connection.onclose = () => { connected.value = false; };
  connection.onmessage = (event) => {
    try {
      const message = JSON.parse(String(event.data)) as { type?: string; data?: string };
      if (message.type === "output" && typeof message.data === "string") lines.value = appendTerminalChunk(lines.value, message.data, maxLines);
    } catch {
      return;
    }
  };
}

watch(lines, async () => {
  await nextTick();
  if (body.value) body.value.scrollTop = body.value.scrollHeight;
});

onMounted(() => {
  connect();
  clockTimer = window.setInterval(() => { clock.value = Date.now(); }, 1000);
});
onUnmounted(() => {
  socket?.close();
  if (clockTimer !== undefined) window.clearInterval(clockTimer);
});
</script>

<template>
  <section class="agent-hud" :class="[`hud-${state.tone}`, { minimized }]" :aria-label="`Agente ${item.title}`">
    <i class="hud-corner tl" /><i class="hud-corner br" />
    <header>
      <span class="hud-dot" aria-hidden="true" />
      <strong>{{ item.title }}</strong>
      <span class="hud-state">{{ state.label }}</span>
      <span v-if="elapsed && item.running" class="hud-time">{{ elapsed }}</span>
      <button type="button" :aria-label="minimized ? 'Expandir' : 'Minimizar'" :title="minimized ? 'Expandir' : 'Minimizar'" @click="minimized = !minimized"><i class="fa-solid" :class="minimized ? 'fa-chevron-down' : 'fa-minus'" /></button>
      <button type="button" aria-label="Abrir na página Terminal" title="Abrir na página Terminal" @click="emit('open')"><i class="fa-solid fa-up-right-from-square" /></button>
      <button type="button" aria-label="Dispensar" title="Dispensar (o terminal continua)" @click="emit('dismiss')"><i class="fa-solid fa-xmark" /></button>
    </header>
    <p class="hud-activity" :title="lastActivity"><span>&gt;</span> {{ lastActivity }}</p>
    <div v-show="!minimized" ref="body" class="hud-body"><pre>{{ lines.join("\n") }}<span v-if="item.running" class="hud-cursor">▋</span></pre></div>
  </section>
</template>

<style scoped>
.agent-hud { position: relative; width: 340px; max-width: calc(100vw - 32px); border: 1px solid var(--hairline-strong); border-radius: var(--r-sm); background: #0b0c0e; box-shadow: 0 0 0 1px rgba(219, 88, 42, .08), 0 14px 40px rgba(0, 0, 0, .55), 0 0 24px rgba(219, 88, 42, .08); font-family: var(--font-mono); animation: hud-in .22s var(--ease) backwards; }
.agent-hud.minimized .hud-activity { padding-bottom: 8px; }
.agent-hud.hud-ok { box-shadow: 0 0 0 1px rgba(143, 197, 138, .12), 0 14px 40px rgba(0, 0, 0, .55); }
.agent-hud.hud-fail { box-shadow: 0 0 0 1px rgba(224, 108, 108, .2), 0 14px 40px rgba(0, 0, 0, .55); }
.hud-corner { position: absolute; width: 9px; height: 9px; border: 1px solid var(--accent); pointer-events: none; }
.hud-corner.tl { top: -1px; left: -1px; border-right: 0; border-bottom: 0; }
.hud-corner.br { right: -1px; bottom: -1px; border-left: 0; border-top: 0; }
header { display: flex; align-items: center; gap: 8px; padding: 7px 8px 5px 10px; font-size: 10px; letter-spacing: .04em; color: var(--text-dim); }
header strong { flex: 1; min-width: 0; overflow: hidden; color: var(--text); font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }
header button { display: grid; width: 22px; height: 22px; flex: none; place-items: center; border: none; color: var(--text-dim); background: transparent; cursor: pointer; font-size: 11px; }
header button:hover { color: var(--accent-soft); }
.hud-dot { width: 6px; height: 6px; border-radius: 50%; background: var(--text-faint); }
.hud-live .hud-dot { background: var(--accent); animation: hud-pulse 1.2s ease-in-out infinite; }
.hud-ok .hud-dot { background: #8fc58a; }
.hud-fail .hud-dot { background: #e06c6c; }
.hud-state { color: var(--accent-soft); text-transform: uppercase; }
.hud-time { color: var(--text-faint); }
.agent-hud.hud-ask { box-shadow: 0 0 0 1px rgba(224, 166, 58, .35), 0 14px 40px rgba(0, 0, 0, .55); }
.hud-ask .hud-dot { background: var(--warn); animation: hud-pulse .8s ease-in-out infinite; }
.hud-ask .hud-state { color: var(--warn); }
.hud-ok .hud-state { color: #8fc58a; }
.hud-fail .hud-state { color: #e06c6c; }
.hud-activity { margin: 0; padding: 0 10px 7px; overflow: hidden; color: var(--text); font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
.hud-activity span { color: var(--accent); }
.hud-body { max-height: 220px; overflow-y: auto; padding: 8px 10px; border-top: 1px solid var(--hairline); background: rgba(0, 0, 0, .35); }
.hud-body pre { margin: 0; color: #b9b3aa; font: inherit; font-size: 10.5px; line-height: 1.5; white-space: pre-wrap; word-break: break-word; }
.hud-cursor { color: var(--accent); animation: hud-blink 1s steps(2) infinite; }
@keyframes hud-in { from { opacity: 0; transform: translateY(8px); } }
@keyframes hud-pulse { 50% { opacity: .35; } }
@keyframes hud-blink { 50% { opacity: 0; } }
@media (prefers-reduced-motion: reduce) { .agent-hud, .hud-dot, .hud-cursor { animation: none; } }
</style>
