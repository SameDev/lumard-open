<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { agentHistoryDaySchema, type AgentHistoryTurn } from "@lumard/contracts";
import { useMission } from "../../composables/useMission.js";
import { buildTimeline } from "../../lib/agentTimeline.js";
import { request, token } from "../../lib/api.js";

const props = defineProps<{ localControl: boolean }>();
const emit = defineEmits<{ open: [] }>();

const historyMs = 30_000;
const shortList = 5;
const rowsStorageKey = "lumard.timelineRows";
const { mission, summary, now, loaded, error, refresh } = useMission(() => props.localControl);
const turns = ref<AgentHistoryTurn[]>([]);
const historyRead = ref(false);
const expanded = ref(false);
let timer: number | undefined;

const timeline = computed(() => buildTimeline([...mission.value.needsYou, ...mission.value.working, ...mission.value.done, ...mission.value.open], turns.value, now.value));
const ready = computed(() => (loaded.value || Boolean(error.value)) && historyRead.value);
const waiting = computed(() => timeline.value.rows.filter((row) => row.group === "needsYou").length);
const rows = computed(() => (expanded.value ? timeline.value.rows : timeline.value.rows.slice(0, Math.max(shortList, waiting.value))));
const collapsible = computed(() => timeline.value.rows.length > Math.max(shortList, waiting.value));
const reservedRows = Math.min(shortList, Number(window.localStorage.getItem(rowsStorageKey)) || 0);
const legend = [["done", "timeline.requestDone"], ["running", "timeline.running"], ["waiting", "timeline.waiting"], ["failed", "timeline.testFailed"]] as const;

async function loadHistory() {
  if (!token.value) return;
  turns.value = await request<unknown>("/v1/agent-history").then((body) => agentHistoryDaySchema.parse(body).turns).catch(() => turns.value);
  historyRead.value = true;
}

watch(token, () => { void refresh(); void loadHistory(); });
watch([ready, () => rows.value.length], () => { if (ready.value) window.localStorage.setItem(rowsStorageKey, String(rows.value.length)); });

onMounted(() => {
  void loadHistory();
  timer = window.setInterval(() => { if (!document.hidden) void loadHistory(); }, historyMs);
});
onUnmounted(() => window.clearInterval(timer));
</script>

<template>
  <section class="band timeline" :aria-label="t('timeline.label')">
    <header>
      <h2>{{ t("nav.agents") }}</h2>
      <ul v-if="ready && rows.length" class="legend" :aria-label="t('timeline.legend')"><li v-for="[state, label] in legend" :key="state"><i :class="state" />{{ t(label) }}</li></ul>
      <p v-else>{{ error ? t("timeline.unread") : ready ? t("timeline.none") : t("agents.readingMachineEllipsis") }}</p>
    </header>
    <div v-if="!ready && reservedRows" class="reserved" :style="{ '--rows': reservedRows }" aria-hidden="true" />
    <template v-else-if="ready && rows.length">
      <p class="visually-hidden">{{ summary }}</p>
      <div class="axis" aria-hidden="true"><div><span v-for="hour in timeline.hours" :key="hour.label" :style="{ left: `${hour.left}%` }">{{ hour.label }}</span></div></div>
      <button v-for="row in rows" :key="row.key" type="button" class="row" @click="emit('open')">
        <span class="who"><b :title="row.project">{{ row.project }}</b><small>{{ row.agent }}</small></span>
        <span class="track" aria-hidden="true">
          <u v-for="hour in timeline.hours" :key="hour.label" :style="{ left: `${hour.left}%` }" />
          <i v-for="(segment, index) in row.segments" :key="index" :class="segment.state" :style="{ left: `${segment.left}%`, width: `${segment.width}%` }" />
          <s :style="{ left: `${timeline.now}%` }" />
        </span>
        <em :class="row.group">{{ row.label }}</em>
      </button>
      <button v-if="collapsible" type="button" class="action-link more" :aria-expanded="expanded" @click="expanded = !expanded">{{ expanded ? t("common.showLess") : t("timeline.seeAll", { count: timeline.rows.length }) }}</button>
    </template>
  </section>
</template>

<style scoped>
.timeline { padding: 22px var(--page-x) 24px; }
header { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 24px; margin-bottom: 14px; }
header p { margin: 0; color: var(--text-dim); }
h2 { margin: 0; font-size: 17px; font-weight: 600; }
.legend { display: flex; flex-wrap: wrap; gap: 4px 18px; margin: 0 0 0 auto; padding: 0; color: var(--text-dim); font-size: 14px; list-style: none; }
.legend li { display: flex; align-items: center; gap: 7px; }
.legend i { width: 16px; height: 8px; border-radius: 1px; }
.done { background: #6b6764; }
.running { background: var(--text); }
.waiting { background: var(--turn); }
.failed { background: repeating-linear-gradient(135deg, #f08a78 0 3px, #5d2017 3px 6px); }
.axis, .row { display: grid; grid-template-columns: 230px minmax(0, 1fr) 130px; gap: 0 20px; }
.axis div { position: relative; grid-column: 2; height: 20px; color: var(--text-dim); font: 13px/1.2 var(--font-mono); font-variant-numeric: tabular-nums; }
.axis span { position: absolute; transform: translateX(-50%); }
.axis span:first-child { transform: none; }
.row { align-items: center; width: 100%; min-height: 54px; padding: 0; border-top: 1px solid var(--hairline); color: inherit; background: none; cursor: pointer; text-align: left; }
.row:hover b { text-decoration: underline; text-underline-offset: 3px; }
.more { margin-top: 12px; }
.reserved { height: calc(20px + var(--rows) * 55px); }
.who { min-width: 0; }
.who b, .who small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.who b { font-weight: 500; }
.who small { color: var(--text-dim); font-size: 14px; }
.track { position: relative; height: 54px; }
.track > * { position: absolute; }
.track u, .track s { top: 0; bottom: 0; width: 1px; background: #2d2b2a; }
.track s { background: var(--text); }
.track i { top: 17px; min-width: 3px; height: 20px; border-radius: 1px; }
em { font-style: normal; font-weight: 500; text-align: right; }
em.needsYou { color: var(--turn-text); }
em.past, em.open, em.done { color: var(--text-dim); background: none; }
@media (max-width: 1100px) { .axis, .row { grid-template-columns: 170px minmax(0, 1fr) 110px; } }
@media (max-width: 700px) {
  .legend { margin-left: 0; }
  .axis { grid-template-columns: minmax(0, 1fr); }
  .axis div { grid-column: 1; }
  .axis span:nth-child(even) { display: none; }
  .row { grid-template-columns: minmax(0, 1fr) auto; padding-top: 10px; }
  .track { grid-row: 2; grid-column: 1 / -1; height: 36px; }
  .track i { top: 10px; height: 16px; }
}
</style>
