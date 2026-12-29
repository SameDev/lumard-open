<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useMission } from "../../composables/useMission.js";
import { formatElapsed } from "../../lib/agentReview.js";
import { request, token } from "../../lib/api.js";
import { clashing, pillHeadline, permissionHeight, pillMarks, pillSize, tightestUsage, usageWarning, type MissionItem } from "../../lib/mission.js";
import AgentMark from "./AgentMark.vue";
import PermissionAnswer from "./PermissionAnswer.vue";
import UsageMeter from "./UsageMeter.vue";

const localControl = ref(false);
const { mission, usage, now, loaded, error, refresh } = useMission(() => localControl.value);

const items = computed(() => [...mission.value.needsYou, ...mission.value.working, ...mission.value.done, ...mission.value.open]);
const headline = computed(() => (error.value ? "Lumard sem resposta" : loaded.value ? pillHeadline(mission.value) : "lendo a máquina…"));
const urgent = computed(() => mission.value.needsYou.length > 0 || clashing(mission.value).length > 0);
const expanded = ref(false);
const note = ref("");
const questionHeight = computed(() => (asking.value ? permissionHeight(asking.value.permission) : 0));
/** One question at a time: the oldest that can be answered from here. */
const asking = computed(() => {
  for (const item of mission.value.needsYou) {
    if (item.source.kind === "session" && item.source.session.permission) return { key: item.key, pid: item.source.session.pid, permission: item.source.session.permission };
  }
  return null;
});
const size = computed(() => pillSize(expanded.value, items.value.length, urgent.value, usage.value.length, questionHeight.value));
const tightest = computed(() => (urgent.value || error.value ? null : tightestUsage(usage.value)));

const collapseMs = 700;
let collapseTimer: number | undefined;
let pressedAt: { x: number; y: number } | undefined;
let dragged = false;

watch(size, (next, previous) => {
  if (previous && next.width === previous.width && next.height === previous.height) return;
  void invoke("resize_pill", { width: next.width, height: next.height }).catch(() => undefined);
}, { immediate: true });

const elapsed = (item: MissionItem) => (item.since ? formatElapsed(now.value - Date.parse(item.since)) : "");

async function loadSettings() {
  try {
    localControl.value = (await request<{ preferences: { localControl: boolean } }>("/v1/settings")).preferences.localControl;
  } catch { localControl.value = false; }
}

function keepOpen() { window.clearTimeout(collapseTimer); }
function collapseSoon() {
  keepOpen();
  collapseTimer = window.setTimeout(() => { expanded.value = false; }, collapseMs);
}

function pointerDown(event: PointerEvent) {
  dragged = false;
  pressedAt = event.button === 0 ? { x: event.clientX, y: event.clientY } : undefined;
}

function pointerMove(event: PointerEvent) {
  if (!pressedAt || dragged || event.buttons !== 1) return;
  if (Math.hypot(event.clientX - pressedAt.x, event.clientY - pressedAt.y) < 4) return;
  dragged = true;
  void getCurrentWindow().startDragging().catch(() => undefined);
}

function toggle() {
  if (dragged) { dragged = false; return; }
  expanded.value = !expanded.value;
  note.value = "";
  if (expanded.value) void loadSettings();
}

function openPage() {
  expanded.value = false;
  void invoke("open_agents").catch(() => undefined);
}

async function choose(item: MissionItem) {
  if (item.source.kind !== "session" || !localControl.value) { openPage(); return; }
  note.value = "";
  try {
    await request(`/v1/agent-sessions/${item.source.session.pid}/focus`, { method: "POST" });
    expanded.value = false;
  } catch (cause) {
    note.value = cause instanceof Error ? cause.message : "Não foi possível trazer a janela.";
  }
}

function hide() {
  expanded.value = false;
  void invoke("set_pill_visible", { visible: false }).catch(() => undefined);
}

onMounted(async () => {
  document.documentElement.style.background = "transparent";
  document.body.style.background = "transparent";
  document.body.style.minWidth = "0";
  document.body.style.overflow = "hidden";
  if (!token.value) {
    try { token.value = (await invoke<string>("read_local_auth_token")).trim(); }
    catch { /* no navegador, o token vem pela variável VITE_LUMARD_TOKEN */ }
  }
  await loadSettings();
  await refresh();
});
</script>

<template>
  <main class="pill" :class="{ expanded, urgent }" @pointerenter="keepOpen" @pointerleave="collapseSoon">
    <button type="button" class="pill-head" :aria-expanded="expanded" title="Clique para ver os agentes · arraste para mover" @pointerdown="pointerDown" @pointermove="pointerMove" @click="toggle">
      <span v-if="items.length && !expanded" class="marks" aria-hidden="true"><AgentMark v-for="item in items.slice(0, pillMarks)" :key="item.key" :agent="item.agent" :group="item.group" /></span>
      <span class="headline" aria-live="polite">{{ headline }}</span>
      <span v-if="tightest && !expanded" class="limits"><AgentMark :agent="tightest.agent" group="open" class="limits-mark" /><span v-for="window in tightest.windows" :key="window.label" :class="{ high: window.usedPercent >= usageWarning }">{{ window.label }} {{ Math.round(window.usedPercent) }}%</span></span>
    </button>
    <template v-if="expanded">
      <ul>
        <li v-for="item in items" :key="item.key">
          <button type="button" class="row" :class="[item.group, { clash: item.clash }]" @click="choose(item)">
            <AgentMark class="row-mark" :agent="item.agent" :group="item.group" />
            <strong>{{ item.project }}</strong>
            <time>{{ elapsed(item) }}</time>
            <span>{{ item.group === "needsYou" ? item.text : item.clash || item.text }}</span>
          </button>
          <PermissionAnswer v-if="asking?.key === item.key" class="question" :style="{ height: `${questionHeight}px` }" :pid="asking.pid" :permission="asking.permission" :disabled="!localControl" @answered="refresh" />
        </li>
      </ul>
      <div v-if="usage.length" class="plans"><UsageMeter v-for="item in usage" :key="item.agent" :usage="item" :now="now" /></div>
      <footer>
        <p v-if="note" role="alert">{{ note }}</p>
        <template v-else>
          <button type="button" @click="openPage">ver todos no Lumard</button>
          <button type="button" @click="hide">esconder</button>
        </template>
      </footer>
    </template>
  </main>
</template>

<style scoped>
.pill { display: flex; flex-direction: column; width: 100vw; height: 100vh; overflow: hidden; border: 1px solid var(--hairline-strong); border-radius: 18px; --mark-ground: var(--surface-0); background: var(--surface-0); color: var(--text); user-select: none; }
.pill.urgent { border-color: var(--accent); }
.pill-head, .row, footer button { border: 0; background: none; color: inherit; font: inherit; cursor: pointer; }
.pill-head { display: flex; flex: 0 0 34px; align-items: center; justify-content: center; gap: 12px; min-width: 0; padding: 0 16px; }
.expanded .pill-head { flex-basis: 42px; justify-content: flex-start; border-bottom: 1px solid var(--hairline); }
.headline { overflow: hidden; font-size: 13px; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.limits { display: flex; flex: none; align-items: center; gap: 8px; padding-left: 12px; border-left: 1px solid var(--hairline-strong); color: var(--text-dim); font-family: var(--font-mono); font-size: 11px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.limits-mark { --size: 14px; }
.limits-mark :deep(svg) { opacity: 1; }
.limits .high { color: var(--accent-soft); }
.plans { flex: none; padding: 6px 16px; border-top: 1px solid var(--hairline); }
.marks { display: flex; flex: none; align-items: center; gap: 10px; }
.marks .mark { --size: 18px; }
ul { flex: 1; min-height: 0; margin: 0; padding: 0; overflow-y: auto; list-style: none; }
li + li { border-top: 1px solid var(--rule); }
.question { --permission-text: 72px; padding: 4px 16px 12px 54px; }
.question :deep(pre) { flex: 0 1 auto; }
.row { display: grid; grid-template-columns: 24px minmax(0, 1fr) auto; align-items: center; column-gap: 14px; width: 100%; height: 57px; padding: 0 16px; text-align: left; }
.row:hover { background: var(--surface-2); }
.row-mark { --size: 24px; grid-row: 1 / 3; grid-column: 1; }
li strong, .row > span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
li strong { grid-row: 1; grid-column: 2; align-self: end; font-size: 14px; font-weight: 500; }
li time { grid-row: 1; grid-column: 3; align-self: end; color: var(--text-faint); font-family: var(--font-mono); font-size: 11px; font-variant-numeric: tabular-nums; }
.row > span:last-child { grid-row: 2; grid-column: 2 / -1; align-self: start; margin-top: 2px; color: var(--text-dim); font-size: 12px; }
li .needsYou > span:last-child, li .clash > span:last-child { color: var(--accent-soft); }
footer { display: flex; flex: 0 0 38px; align-items: center; justify-content: space-between; padding: 0 16px; border-top: 1px solid var(--hairline); font-size: 12px; }
footer button { padding: 4px 0; color: var(--text-dim); }
footer button:hover { color: var(--text); }
footer p { overflow: hidden; margin: 0; color: var(--danger); text-overflow: ellipsis; white-space: nowrap; }
button:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }
</style>
