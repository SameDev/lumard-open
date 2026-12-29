<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { onMounted, ref } from "vue";
import { agentRunDiffSchema, agentTurnReportSchema, type AgentRunDiff, type AgentTurnReport } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { checkText } from "../../lib/mission.js";
import MarkdownContent from "../MarkdownContent.vue";
import DiffView from "../terminal/DiffView.vue";

const props = defineProps<{ pid: number }>();

const report = ref<AgentTurnReport | null>(null);
const error = ref("");
const openPath = ref("");
const diff = ref<AgentRunDiff | null>(null);
const diffError = ref("");

const message = (cause: unknown, fallback: string) => (cause instanceof Error ? cause.message : fallback);

async function load() {
  try {
    report.value = agentTurnReportSchema.parse(await request<unknown>(`/v1/agent-sessions/${props.pid}/report`));
  } catch (cause) { error.value = message(cause, t("agents.changesFailed")); }
}

async function toggle(path: string) {
  diff.value = null;
  diffError.value = "";
  openPath.value = openPath.value === path ? "" : path;
  if (!openPath.value) return;
  try {
    const loaded = agentRunDiffSchema.parse(await request<unknown>(`/v1/agent-sessions/${props.pid}/diff?path=${encodeURIComponent(path)}`));
    if (openPath.value === path) diff.value = loaded;
  } catch (cause) {
    if (openPath.value === path) diffError.value = message(cause, t("agents.diffFailed"));
  }
}

onMounted(load);
</script>

<template>
  <div class="report">
    <p v-if="error" class="bad" role="alert">{{ error }}</p>
    <p v-else-if="!report" class="quiet">{{ t("agents.readingChanges") }}</p>
    <template v-else>
      <section v-if="report.message" :aria-label="t('agents.whatItSaid')">
        <h4>{{ t("agents.whatItSaid") }}</h4>
        <MarkdownContent class="said" :content="report.message" />
      </section>

      <section v-if="report.checks.length">
        <h4>{{ t("agents.testsSeen") }}</h4>
        <ul>
          <li v-for="check in report.checks" :key="check.command" class="check"><code>{{ check.command }}</code><span :class="{ good: check.passed && !check.outdated, bad: check.passed === false }">{{ checkText(check) }}</span></li>
        </ul>
      </section>

      <section>
        <h4>{{ t("agents.sinceLastRequest") }}</h4>
        <p v-if="!report.compared" class="quiet">{{ t("agents.noComparison") }}</p>
        <p v-else-if="!report.files.length && !report.commits.length && !report.reverted.length" class="quiet">{{ t("agents.noFilesChanged") }}</p>
        <p v-if="report.branchChanged">{{ t("agents.switchedBranch") }} <code>{{ report.branch }}</code>.</p>
        <ul v-if="report.commits.length" class="commits"><li v-for="commit in report.commits" :key="commit"><code>{{ commit }}</code></li></ul>
        <ul v-if="report.files.length">
          <li v-for="file in report.files" :key="file.path">
            <button type="button" class="file" :aria-expanded="openPath === file.path" @click="toggle(file.path)">
              <code>{{ file.path }}</code>
              <small v-if="file.wasDirty">{{ t("agents.alreadyChanged") }}</small>
              <span v-if="file.added !== null || file.deleted !== null" class="count"><b class="good">+{{ file.added ?? 0 }}</b> <b class="bad">−{{ file.deleted ?? 0 }}</b></span>
              <span v-else class="count">{{ t("agents.newOrBinary") }}</span>
            </button>
            <template v-if="openPath === file.path">
              <p v-if="diffError" class="bad" role="alert">{{ diffError }}</p>
              <DiffView v-else-if="diff" :text="diff.diff" :truncated="diff.truncated" :split="false" :path="file.path" />
            </template>
          </li>
        </ul>
        <p v-if="report.hiddenFiles" class="quiet">{{ t("agents.moreFiles", { count: report.hiddenFiles }) }}</p>
        <p v-if="report.reverted.length" class="bad">{{ t("agents.vanishedChanges", { files: report.reverted.join(", ") }) }}</p>
      </section>
    </template>
  </div>
</template>

<style scoped>
.report { display: grid; gap: 18px; min-width: 0; padding: 14px 0 2px; }
section { min-width: 0; }
h4 { margin: 0 0 8px; color: var(--text-dim); font-size: 14px; font-weight: 500; }
ul { margin: 0; padding: 0; list-style: none; }
p { margin: 0 0 6px; font-size: 14px; line-height: 1.5; overflow-wrap: anywhere; }
code { font-family: var(--font-mono); font-size: 14px; overflow-wrap: anywhere; }
.said { max-height: 260px; overflow: auto; font-size: 14px; }
.check { display: flex; align-items: baseline; justify-content: space-between; gap: 16px; padding: 4px 0; font-size: 14px; }
.check span { flex: none; color: var(--text-dim); }
.commits { margin-bottom: 8px; }
.commits li { padding: 3px 0; }
.file { display: flex; align-items: baseline; gap: 12px; width: 100%; padding: 5px 0; border: 0; background: none; color: var(--text); font: inherit; text-align: left; cursor: pointer; }
.file:hover code { text-decoration: underline; text-underline-offset: 3px; }
.file:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.file small { flex: none; color: var(--text-dim); font-size: 14px; }
.count { flex: none; margin-left: auto; color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; font-variant-numeric: tabular-nums; }
b { font-weight: 400; }
.quiet { color: var(--text-dim); }
.report .good { color: var(--ok); }
.report .bad { color: var(--danger); }
</style>
