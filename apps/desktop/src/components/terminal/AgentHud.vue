<script setup lang="ts">
import { t } from "../../i18n/index.js";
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

const lastActivity = computed(() => [...lines.value].reverse().find((line) => line.trim())?.trim() ?? t("hud.waitingOutput"));
const state = computed(() => {
  if (run.value && needsAnswer(run.value)) return { label: t("hud.needsAnswer"), tone: "ask" };
  if (props.item.running) return { label: t("hud.working"), tone: "live" };
  return props.item.exitCode === 0 ? { label: t("hud.done"), tone: "ok" } : { label: t("hud.failed", { code: props.item.exitCode === null ? "" : ` (${props.item.exitCode})` }), tone: "fail" };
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
  <section class="agent-hud band" :class="[`hud-${state.tone}`, { minimized }]" :aria-label="t('hud.label', { title: item.title })">
    <header>
      <span class="hud-dot" aria-hidden="true" />
      <strong>{{ item.title }}</strong>
      <span class="hud-state">{{ state.label }}</span>
      <span v-if="elapsed && item.running" class="hud-time">{{ elapsed }}</span>
      <button type="button" :aria-label="minimized ? t('common.expand') : t('hud.minimize')" :title="minimized ? t('common.expand') : t('hud.minimize')" @click="minimized = !minimized"><i :class="minimized ? 'icon-[lucide--chevron-down]' : 'icon-[lucide--minus]'" /></button>
      <button type="button" :aria-label="t('terminal.openInPage')" :title="t('terminal.openInPage')" @click="emit('open')"><i class="icon-[lucide--external-link]" /></button>
      <button type="button" :aria-label="t('common.dismiss')" :title="t('hud.dismissHint')" @click="emit('dismiss')"><i class="icon-[lucide--x]" /></button>
    </header>
    <p class="hud-activity" :title="lastActivity">{{ lastActivity }}</p>
    <div v-show="!minimized" ref="body" class="hud-body"><pre>{{ lines.join("\n") }}<span v-if="item.running" class="hud-cursor">▋</span></pre></div>
  </section>
</template>

<style scoped>
.agent-hud { width: 360px; max-width: calc(100vw - 32px); border: 1px solid var(--hairline-strong); border-radius: var(--r-md); overflow: hidden; box-shadow: 0 8px 24px rgb(0 0 0 / .22); animation: hud-in .2s var(--ease) backwards; }
.agent-hud.hud-ask { border-color: var(--turn); }
header { display: flex; align-items: center; gap: 9px; padding: 8px 8px 4px 14px; font-size: 14px; }
header strong { flex: 1; min-width: 0; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
header button { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: var(--r-xs); color: var(--text-dim); background: none; }
header button:hover { color: var(--text); background: var(--surface-1); }
.hud-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text); }
.hud-ok .hud-dot { background: var(--ok); }
.hud-fail .hud-dot { background: var(--danger); }
.hud-ask .hud-dot { background: var(--turn); }
.hud-state, .hud-time { color: var(--text-dim); font-variant-numeric: tabular-nums; }
.hud-ask .hud-state { color: var(--turn-text); font-weight: 500; }
.hud-ok .hud-state { color: var(--ok); }
.hud-fail .hud-state { color: var(--danger); }
.hud-activity { margin: 0; padding: 0 14px 10px; overflow: hidden; color: var(--text-dim); font: 13px/1.5 var(--font-mono); text-overflow: ellipsis; white-space: nowrap; }
.hud-body { max-height: 220px; overflow-y: auto; padding: 10px 14px; border-top: 1px solid var(--hairline); }
.hud-body pre { margin: 0; color: var(--text-dim); font: 13px/1.5 var(--font-mono); white-space: pre-wrap; word-break: break-word; }
@keyframes hud-in { from { opacity: 0; transform: translateY(8px); } }
@media (prefers-reduced-motion: reduce) { .agent-hud { animation: none; } }
</style>
