<script setup lang="ts">
import { t, type MessageKey } from "../../i18n/index.js";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { agentAnswersSchema, agentHooksResponseSchema, agentHooksSchema, type AgentHooks, type AgentRun } from "@lumard/contracts";
import { useMission } from "../../composables/useMission.js";
import { usePullRequests } from "../../composables/usePullRequests.js";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { agentNames, terminalOf, type MissionGroup, type MissionItem } from "../../lib/mission.js";
import AgentTimeline from "../today/AgentTimeline.vue";
import AgentHistory from "./AgentHistory.vue";
import AgentMark from "./AgentMark.vue";
import AgentSection from "./AgentSection.vue";
import PullRequestList from "./PullRequestList.vue";
import UsageMeter from "./UsageMeter.vue";

const props = defineProps<{ localControl: boolean }>();
const emit = defineEmits<{ open: [terminalId: string] }>();

const { mission, summary, usage, now, loaded, error, refresh } = useMission(() => props.localControl);

const sections: Array<{ group: MissionGroup; title: MessageKey }> = [
  { group: "working", title: "agents.groupWorking" },
  { group: "done", title: "agents.groupDone" },
  { group: "open", title: "agents.groupOpen" }
];
const visible = computed(() => sections.filter((section) => mission.value[section.group].length > 0));

const busy = ref("");
const actionError = ref("");


async function act(item: MissionItem, action: () => Promise<unknown>, fallback: string) {
  if (busy.value) return;
  busy.value = item.key;
  actionError.value = "";
  try {
    await action();
    await refresh();
  } catch (cause) {
    actionError.value = cause instanceof Error ? cause.message : fallback;
  } finally {
    busy.value = "";
  }
}

function answer(item: MissionItem, run: AgentRun, choice: "approve" | "deny") {
  return act(item, () => request(`/v1/agent-runs/${encodeURIComponent(run.fullId)}/answer`, { method: "POST", body: JSON.stringify({ choice, seen: run.promptExcerpt }) }), t("agents.answerFailed"));
}

function focusWindow(item: MissionItem, pid: number) {
  return act(item, () => request(`/v1/agent-sessions/${pid}/focus`, { method: "POST" }), t("agents.focusWindowFailed"));
}

async function stop(item: MissionItem) {
  const confirmed = await confirmDialog({ title: t("agents.stopTitle"), message: t("agents.stopMessage", { agent: agentNames[item.agent] ?? item.agent, project: item.project }), confirmLabel: t("common.stop"), danger: true });
  if (confirmed) await act(item, () => request(`/v1/terminals/${encodeURIComponent(terminalOf(item))}`, { method: "DELETE" }), t("agents.stopFailed"));
}

const hooks = ref<AgentHooks[]>([]);
const hooksBusy = ref(false);
const hooksNote = ref("");
const hooksError = ref("");
const pendingHooks = computed(() => hooks.value.filter((item) => item.status === "missing" || item.status === "outdated"));
const claudeHooks = computed(() => hooks.value.find((item) => item.agent === "claude"));
const claudePending = computed(() => pendingHooks.value.find((item) => item.agent === "claude"));
const codexInstalled = computed(() => hooks.value.some((item) => item.agent === "codex" && item.status === "installed"));

const hooksText: Record<AgentHooks["status"], MessageKey> = {
  installed: "agents.hooksInstalled",
  outdated: "agents.hooksOutdated",
  missing: "agents.hooksMissing",
  unreadable: "agents.hooksUnreadable",
  absent: "agents.hooksAbsent"
};

async function loadHooks() {
  try {
    hooks.value = agentHooksResponseSchema.parse(await request<unknown>("/v1/agent-hooks")).agents;
  } catch (cause) {
    hooksError.value = cause instanceof Error ? cause.message : t("agents.hooksReadFailed");
  }
}

async function changeHooks(targets: AgentHooks[], install: boolean) {
  if (hooksBusy.value || !targets.length) return;
  const names = targets.map((item) => agentNames[item.agent] ?? item.agent).join(", ");
  const paths = targets.map((item) => item.path).join(", ");
  const confirmed = await confirmDialog(install
    ? { title: t("agents.trackTitle", { names }), message: t("agents.trackMessage", { paths, claudeNote: targets.some((item) => item.agent === "claude") ? t("agents.trackClaudeNote") : "" }), confirmLabel: t("agents.track") }
    : { title: t("agents.untrackTitle", { names }), message: t("agents.untrackMessage", { paths }), confirmLabel: t("common.remove"), danger: true });
  if (!confirmed) return;
  hooksBusy.value = true;
  hooksError.value = "";
  hooksNote.value = "";
  try {
    for (const target of targets) {
      const changed = agentHooksSchema.parse(await request<unknown>(`/v1/agent-hooks/${target.agent}`, { method: install ? "POST" : "DELETE" }));
      hooks.value = hooks.value.map((item) => (item.agent === changed.agent ? changed : item));
    }
    hooksNote.value = install ? t("agents.trackDone") : t("agents.untrackDone");
  } catch (cause) {
    hooksError.value = cause instanceof Error ? cause.message : t("agents.hooksChangeFailed");
  } finally {
    hooksBusy.value = false;
  }
}

const answersEnabled = ref<boolean | null>(null);
const answersError = ref("");

async function loadAnswers() {
  try {
    answersEnabled.value = agentAnswersSchema.parse(await request<unknown>("/v1/agent-answers")).enabled;
  } catch { answersEnabled.value = null; }
}

async function toggleAnswers() {
  const enabled = !answersEnabled.value;
  if (enabled && !await confirmDialog({ title: t("agents.answerHereTitle"), message: t("agents.answerHereMessage"), confirmLabel: t("common.turnOn") })) return;
  answersError.value = "";
  try {
    answersEnabled.value = agentAnswersSchema.parse(await request<unknown>("/v1/agent-answers", { method: "PUT", body: JSON.stringify({ enabled }) })).enabled;
  } catch (cause) {
    answersError.value = cause instanceof Error ? cause.message : t("common.optionFailed");
  }
}

const { status: pulls, error: pullsError, setEnabled: setPulls } = usePullRequests();
const pullsText = computed(() => {
  if (!pulls.value?.enabled) return t("pulls.intro");
  if (!pulls.value.checkedAt) return t("pulls.reading");
  if (pulls.value.failed) return t("pulls.unreadable");
  return pulls.value.pulls.length ? t("pulls.watching") : t("pulls.none");
});

async function togglePulls() {
  const enabled = !pulls.value?.enabled;
  if (enabled && !await confirmDialog({ title: t("pulls.followTitle"), message: t("pulls.followMessage"), confirmLabel: t("common.turnOn") })) return;
  await setPulls(enabled);
}

const pillVisible = ref<boolean | null>(null);
let unlistenPill: (() => void) | undefined;

async function togglePill() {
  await invoke("set_pill_visible", { visible: !pillVisible.value }).catch(() => undefined);
}

onMounted(async () => {
  void loadHooks();
  void loadAnswers();
  try {
    pillVisible.value = await invoke<boolean>("pill_visible");
    unlistenPill = await listen<boolean>("pill-visible", (event) => { pillVisible.value = event.payload; });
  } catch { /* no navegador não há janelas flutuantes */ }
});
onUnmounted(() => unlistenPill?.());
</script>

<template>
  <div class="agents">

    <p class="visually-hidden" aria-live="polite">{{ error ? t("agents.machineUnread") : loaded ? summary : t("agents.readingMachine") }}</p>
    <div v-if="error || actionError || mission.needsYou.length" class="waiting">
      <p v-if="error || actionError" class="log-error" role="alert">{{ actionError || error }}</p>
      <AgentSection v-if="mission.needsYou.length" group="needsYou" :title="t('agents.groupNeedsYou')" :items="mission.needsYou" :now="now" :busy="busy" :local-control="localControl" @answer="answer" @focus="focusWindow" @open="emit('open', $event)" @stop="stop" @answered="refresh" />
    </div>
    <AgentTimeline class="agents-band" :local-control="localControl" />
    <div class="log-body">
      <div>
        <AgentSection v-for="section in visible" :key="section.group" :group="section.group" :title="t(section.title)" :items="mission[section.group]" :now="now" :busy="busy" :local-control="localControl" @answer="answer" @focus="focusWindow" @open="emit('open', $event)" @stop="stop" @answered="refresh" />

        <PullRequestList v-if="pulls?.pulls.length" :pulls="pulls.pulls" :local-control="localControl" />
        <AgentHistory />
      </div>

      <aside class="log-margin">
        <section v-if="usage.length || claudePending || claudeHooks?.status === 'installed'" class="margin-block">
          <h2>{{ t("agents.planLimits") }}</h2>
          <UsageMeter v-for="item in usage" :key="item.agent" :usage="item" :now="now" />
          <template v-if="claudePending">
            <p>{{ t("agents.planLimitsHint", { action: claudePending.status === "outdated" ? t("agents.planLimitsUpdate") : t("agents.planLimitsTrack") }) }}</p>
            <button type="button" class="action-primary" :disabled="!localControl || hooksBusy" @click="changeHooks([claudePending], true)">{{ claudePending.status === "outdated" ? t("agents.updateHooks") : t("agents.track") }}</button>
          </template>
          <p v-else-if="!usage.length">{{ t("agents.planLimitsLater") }}</p>
        </section>

        <section v-if="pillVisible !== null" class="margin-block">
          <h2>{{ t("agents.pillTitle") }}</h2>
          <p>{{ t("agents.pillText") }}</p>
          <button type="button" :class="pillVisible ? 'action-secondary' : 'action-primary'" @click="togglePill">{{ pillVisible ? t("agents.hide") : t("agents.show") }}</button>
        </section>

        <section v-if="answersEnabled !== null" class="margin-block">
          <h2>{{ t("agents.answerHere") }}</h2>
          <p v-if="answersEnabled && claudeHooks?.status !== 'installed'">{{ t("agents.answerHereOutdated") }}</p>
          <p v-else>{{ answersEnabled ? t("agents.answerHereOn") : t("agents.answerHereOff") }}</p>
          <button type="button" :class="answersEnabled ? 'action-secondary' : 'action-primary'" :disabled="!localControl && !answersEnabled" @click="toggleAnswers">{{ answersEnabled ? t("common.turnOff") : t("common.turnOn") }}</button>
          <p v-if="answersError" class="log-error" role="alert">{{ answersError }}</p>
        </section>

        <section v-if="pulls" class="margin-block">
          <h2>{{ t("pulls.sectionTitle") }}</h2>
          <p>{{ pullsText }}</p>
          <button type="button" :class="pulls.enabled ? 'action-secondary' : 'action-primary'" @click="togglePulls">{{ pulls.enabled ? t("common.turnOff") : t("common.turnOn") }}</button>
          <p v-if="pullsError" class="log-error" role="alert">{{ pullsError }}</p>
        </section>

        <section class="margin-block">
          <h2>{{ t("agents.trackedTitle") }}</h2>
          <ul class="hooked">
            <li v-for="item in hooks" :key="item.agent">
              <AgentMark :agent="item.agent" :group="item.status === 'installed' ? 'working' : 'open'" class="small" />
              <div><strong>{{ agentNames[item.agent] }}</strong><small>{{ t(hooksText[item.status]) }}</small></div>
              <button v-if="item.status === 'installed'" type="button" class="action-link" :disabled="!localControl || hooksBusy" @click="changeHooks([item], false)">{{ t("common.remove") }}</button>
              <button v-else-if="item.status === 'missing' || item.status === 'outdated'" type="button" class="action-link" :disabled="!localControl || hooksBusy" @click="changeHooks([item], true)">{{ item.status === "outdated" ? t("agents.updateHooks") : t("agents.track") }}</button>
            </li>
          </ul>
          <button v-if="pendingHooks.length > 1" type="button" class="action-primary" :disabled="!localControl || hooksBusy" @click="changeHooks(pendingHooks, true)">{{ t("agents.trackAll") }}</button>
          <p v-if="codexInstalled" class="hint">{{ t("agents.codexHintBefore") }} <code>/hooks</code> {{ t("agents.codexHintAfter") }}</p>
          <p v-if="hooksNote" role="status">{{ hooksNote }}</p>
          <p v-if="hooksError" class="log-error" role="alert">{{ hooksError }}</p>
        </section>

        <p v-if="!localControl" class="off">{{ t("agents.localControlHint") }}</p>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.log-body > div > .log-section:first-of-type { margin-top: 0; }
ul { margin: 0; padding: 0; list-style: none; }
.waiting { padding: 26px var(--page-x) 20px; }
.waiting :deep(.log-section) { margin-top: 0; }
.waiting .log-error { margin: 0 0 14px; }
.log-body { padding: 34px var(--page-x) 48px; }
.margin-block p, .off { margin: 0 0 12px; color: var(--text-dim); font-size: 14px; line-height: 1.5; }
.margin-block .log-error { margin: 12px 0 0; color: var(--danger); }
.margin-block [role="status"] { margin: 12px 0 0; }
.hooked { margin-bottom: 16px; }
.hooked li { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto; column-gap: 12px; align-items: center; padding: 9px 0; border-top: 1px solid var(--rule); }
.hooked li:first-child { border-top: 0; }
.hooked strong, .hooked small { display: block; }
.hooked strong { font-size: 14px; font-weight: 500; }
.hooked small { color: var(--text-dim); font-size: 14px; }
.margin-block .hint { margin: 14px 0 0; }
.hint code { color: var(--text); font-family: var(--font-mono); font-size: 14px; }
.small { --size: 16px; }
.small :deep(i) { display: none; }
.small.working :deep(svg) { opacity: 1; }
dd { margin: 0; color: var(--text-dim); text-align: right; }
button:disabled { cursor: default; opacity: .5; }
</style>
