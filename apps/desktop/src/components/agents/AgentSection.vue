<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
import { ref } from "vue";
import type { AgentRun } from "@lumard/contracts";
import { formatElapsed, needsAnswer } from "../../lib/agentReview.js";
import { agentNames, terminalOf, type MissionGroup, type MissionItem } from "../../lib/mission.js";
import AgentMark from "./AgentMark.vue";
import PermissionAnswer from "./PermissionAnswer.vue";
import TurnReport from "./TurnReport.vue";

const props = defineProps<{ group: MissionGroup; title: string; items: MissionItem[]; now: number; busy: string; localControl: boolean }>();
const emit = defineEmits<{ answer: [item: MissionItem, run: AgentRun, choice: "approve" | "deny"]; focus: [item: MissionItem, pid: number]; open: [terminalId: string]; stop: [item: MissionItem]; answered: [] }>();

const reviewing = ref("");
const reviewable = (item: MissionItem) => item.source.kind === "session" && item.group === "done";

const sincePrefix: Record<MissionGroup, MessageKey> = { needsYou: "agents.sinceWaiting", working: "agents.sinceWorking", done: "agents.sinceDone", open: "agents.sinceOpen" };
const elapsed = (item: MissionItem) => (item.since ? `${t(sincePrefix[item.group])} ${formatElapsed(props.now - Date.parse(item.since))}` : "");
const askingRun = (item: MissionItem): AgentRun | null => (item.source.kind === "run" && needsAnswer(item.source.run) ? item.source.run : null);
/** Commits and destructive requests need a typed word, which only the review has. */
const quickAnswer = (run: AgentRun) => Boolean(run.promptExcerpt) && !run.destructivePrompt && !run.commitRequest;
</script>

<template>
  <section class="log-section" :class="`group-${group}`">
    <header><h2>{{ title }}</h2></header>
    <ul>
      <li v-for="item in items" :key="item.key" :aria-busy="busy === item.key">
        <AgentMark class="mark" :agent="item.agent" :group="item.group" />
        <div class="body">
          <h3>{{ item.project }}</h3>
          <p class="text" :title="item.text">{{ item.text }}</p>
          <p class="detail">{{ agentNames[item.agent] ?? item.agent }}<template v-if="item.detail"> · {{ item.detail }}</template></p>
          <p v-if="item.clash" class="clash" role="status">{{ t("agents.clashWarning", { names: item.clash }) }}</p>
          <PermissionAnswer v-if="item.source.kind === 'session' && item.source.session.permission" class="permission" :pid="item.source.session.pid" :permission="item.source.session.permission" :disabled="!localControl" @answered="emit('answered')" />
          <pre v-if="askingRun(item)?.promptExcerpt">{{ askingRun(item)?.promptExcerpt }}</pre>
        </div>
        <div class="side">
          <time>{{ elapsed(item) }}</time>
          <div class="actions">
            <button v-if="reviewable(item)" type="button" class="action-link" :disabled="!localControl" :aria-expanded="reviewing === item.key" @click="reviewing = reviewing === item.key ? '' : item.key">{{ reviewing === item.key ? t("common.close") : t("agents.whatChanged") }}</button>
            <template v-if="askingRun(item) && quickAnswer(askingRun(item)!)">
              <button type="button" class="action-primary" :disabled="!localControl || Boolean(busy)" @click="emit('answer', item, askingRun(item)!, 'approve')">{{ t("common.approve") }}</button>
              <button type="button" class="action-secondary" :disabled="!localControl || Boolean(busy)" @click="emit('answer', item, askingRun(item)!, 'deny')">{{ t("common.reject") }}</button>
            </template>
            <button v-if="item.source.kind === 'session'" type="button" class="action-link" :disabled="!localControl || Boolean(busy)" @click="emit('focus', item, item.source.session.pid)">{{ t("agents.goToWindow") }}</button>
            <template v-else>
              <button type="button" class="action-link" :disabled="!localControl" @click="emit('open', terminalOf(item))">{{ item.group === "done" ? t("agents.reviewAction") : t("common.open") }}</button>
              <button v-if="item.group === 'working' || item.source.kind === 'terminal'" type="button" class="action-link" :disabled="!localControl || Boolean(busy)" @click="emit('stop', item)">{{ t("common.stop") }}</button>
            </template>
          </div>
        </div>
        <TurnReport v-if="reviewing === item.key && reviewable(item) && item.source.kind === 'session'" :key="item.since ?? item.key" class="turn" :pid="item.source.session.pid" />
      </li>
    </ul>
  </section>
</template>

<style scoped>
ul { margin: 0; padding: 0; list-style: none; }
li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; column-gap: 16px; padding: 18px 0; border-top: 1px solid var(--rule); }
li:first-child { border-top: 0; }
.mark { --size: 28px; margin-top: 1px; }
h3 { margin: 0; overflow-wrap: anywhere; font-size: 18px; font-weight: 500; line-height: 1.35; }
.text { display: -webkit-box; margin: 4px 0 0; overflow: hidden; overflow-wrap: anywhere; font-size: 15px; line-height: 1.45; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
.group-needsYou h3 { color: var(--turn-text); }
.detail { margin: 5px 0 0; overflow-wrap: anywhere; color: var(--text-dim); font-size: 14px; line-height: 1.45; }
pre { max-height: 180px; margin: 10px 0 0; padding: 0 0 0 12px; overflow: auto; border-left: 1px solid var(--hairline-strong); color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; }
.clash { margin: 8px 0 0; overflow-wrap: anywhere; color: var(--danger); font-size: 14px; line-height: 1.45; }
.permission { margin-top: 12px; }
.turn { grid-column: 2 / -1; }
.side { display: grid; align-content: start; justify-items: end; gap: 10px; padding-top: 5px; }
time { color: var(--text-faint); font-family: var(--font-mono); font-size: 14px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px 12px; }
button:disabled { cursor: default; opacity: .5; }
</style>
