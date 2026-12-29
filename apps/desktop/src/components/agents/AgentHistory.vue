<script setup lang="ts">
import { intlLocale, t } from "../../i18n/index.js";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { agentHistoryDaySchema, type AgentHistoryDay } from "@lumard/contracts";
import { clockLabel } from "../../composables/useToday.js";
import { dayMarkdown, daySummary, shiftDay, turnResult } from "../../lib/agentHistory.js";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { agentNames } from "../../lib/mission.js";
import AgentMark from "./AgentMark.vue";

const pollMs = 30_000;
const day = ref<AgentHistoryDay | null>(null);
/** Empty follows today, also past midnight. */
const chosen = ref("");
const error = ref("");
const copied = ref(false);
let timer: number | undefined;

const isToday = computed(() => day.value?.date === day.value?.today);
const title = computed(() => {
  if (!day.value || isToday.value) return t("common.today");
  if (day.value.date === shiftDay(day.value.today, -1)) return t("common.yesterday");
  return new Intl.DateTimeFormat(intlLocale.value, { day: "numeric", month: "long", timeZone: "UTC" }).format(new Date(`${day.value.date}T00:00:00Z`));
});

async function attempt(action: () => Promise<void>, fallback: string) {
  error.value = "";
  try { await action(); }
  catch (cause) { error.value = cause instanceof Error ? cause.message : fallback; }
}

function load() {
  return attempt(async () => {
    const asked = chosen.value;
    const read = agentHistoryDaySchema.parse(await request<unknown>(`/v1/agent-history${asked ? `?date=${asked}` : ""}`));
    if (asked === chosen.value) day.value = read;
  }, t("agentHistory.loadFailed"));
}

function move(days: number) {
  if (!day.value) return;
  const next = shiftDay(day.value.date, days);
  chosen.value = next >= day.value.today ? "" : next;
  copied.value = false;
  void load();
}

async function setEnabled(enabled: boolean) {
  if (enabled && !await confirmDialog({ title: t("agentHistory.keepTitle"), message: t("agentHistory.keepMessage"), confirmLabel: t("agentHistory.keep") })) return;
  await attempt(async () => {
    await request("/v1/agent-history", { method: "PUT", body: JSON.stringify({ enabled }) });
    await load();
  }, t("common.optionFailed"));
}

async function clear() {
  if (!await confirmDialog({ title: t("agentHistory.eraseTitle"), message: t("agentHistory.eraseMessage"), confirmLabel: t("common.erase"), danger: true })) return;
  await attempt(async () => {
    await request("/v1/agent-history", { method: "DELETE" });
    await load();
  }, t("agentHistory.eraseFailed"));
}

function copy() {
  return attempt(async () => {
    await navigator.clipboard.writeText(dayMarkdown(day.value?.turns ?? []));
    copied.value = true;
  }, t("agentHistory.copyFailed"));
}

onMounted(() => {
  void load();
  timer = window.setInterval(() => { if (!document.hidden && !chosen.value) void load(); }, pollMs);
});
onUnmounted(() => window.clearInterval(timer));
</script>

<template>
  <section v-if="day || error" class="log-section history">
    <header>
      <h2>{{ title }}</h2>
      <nav v-if="day?.enabled || day?.turns.length" :aria-label="t('agentHistory.dayLabel')">
        <button type="button" class="action-link" @click="move(-1)">{{ t("agentHistory.previousDay") }}</button>
        <button v-if="!isToday" type="button" class="action-link" @click="move(1)">{{ t("agentHistory.nextDay") }}</button>
      </nav>
    </header>
    <p v-if="error" class="log-error" role="alert">{{ error }}</p>
    <template v-if="day">
      <template v-if="!day.enabled">
        <p class="quiet">{{ t("agentHistory.intro") }}</p>
        <button type="button" class="action-primary" @click="setEnabled(true)">{{ t("agentHistory.keepHistory") }}</button>
      </template>
      <p v-if="day.enabled || day.turns.length" class="quiet" aria-live="polite">{{ daySummary(day.turns) }}</p>
      <ol v-if="day.turns.length">
        <li v-for="turn in day.turns" :key="`${turn.startedAt}-${turn.agent}-${turn.project}`">
          <time>{{ clockLabel(turn.startedAt) }}</time>
          <AgentMark :agent="turn.agent" group="open" class="mark" />
          <div>
            <p :title="turn.task ?? ''"><strong>{{ turn.project }}</strong> {{ turn.task ?? t("agentHistory.noText") }}</p>
            <small>{{ agentNames[turn.agent] ?? turn.agent }} · {{ turnResult(turn) }}</small>
          </div>
        </li>
      </ol>
      <footer v-if="day.enabled || day.turns.length">
        <button v-if="day.turns.length" type="button" class="action-link" @click="copy">{{ copied ? t("common.copied") : t("agentHistory.copySummary") }}</button>
        <button v-if="day.enabled" type="button" class="action-link" @click="setEnabled(false)">{{ t("agentHistory.stopKeeping") }}</button>
        <button type="button" class="action-link" @click="clear">{{ t("agentHistory.eraseAll") }}</button>
      </footer>
    </template>
  </section>
</template>

<style scoped>
ol { margin: 14px 0 0; padding: 0; list-style: none; }
li { display: grid; grid-template-columns: 44px 18px minmax(0, 1fr); column-gap: 14px; align-items: start; padding: 11px 0; border-top: 1px solid var(--rule); }
time { padding-top: 2px; color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; font-variant-numeric: tabular-nums; }
.mark { --size: 18px; margin-top: 1px; }
.mark :deep(i) { display: none; }
.mark :deep(svg) { opacity: 1; }
p { margin: 0; font-size: 14px; line-height: 1.45; overflow-wrap: anywhere; }
li p { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
strong { margin-right: 6px; font-weight: 500; }
small { display: block; margin-top: 3px; color: var(--text-dim); font-size: 14px; line-height: 1.45; overflow-wrap: anywhere; }
.quiet { color: var(--text-dim); font-size: 14px; }
.quiet + .action-primary { margin-top: 12px; }
nav, footer { display: flex; flex-wrap: wrap; gap: 8px 16px; }
footer { margin-top: 12px; }
</style>
