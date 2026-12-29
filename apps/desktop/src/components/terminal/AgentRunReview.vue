<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { agentRunDiffSchema, agentRunReportSchema, agentRunReviewResponseSchema, type AgentRun, type AgentRunReport } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { isRunActive, needsAnswer, reviewFiles, runStateText } from "../../lib/agentReview.js";
import AgentRunChecks from "./AgentRunChecks.vue";
import DiffView from "./DiffView.vue";

const props = defineProps<{ run: AgentRun; availableAgents: Record<string, boolean> }>();
const emit = defineEmits<{ changed: []; handedOff: [terminalId: string] }>();

const report = ref<AgentRunReport | null>(null);
const error = ref("");
const note = ref("");
const busy = ref(false);
const openPath = ref("");
const diffs = ref<Record<string, { text: string; truncated: boolean }>>({});
const feedback = ref("");
const commitMessage = ref("");
const splitView = ref(true);
const approveWord = ref("");
const requiredWord = computed(() => (props.run.commitRequest ? t("wire.commitWord") : t("wire.approveWord")));
const handoffAgent = ref("");
const memoryDrafts = ref<Record<number, { title: string; content: string }>>({});
const savedMemories = ref<Record<number, string>>({});
let timer: number | undefined;

const files = computed(() => (report.value ? reviewFiles(report.value) : []));
const active = computed(() => isRunActive(props.run));
const reviewed = computed(() => props.run.review ?? null);
const isolated = computed(() => props.run.isolated === true);
const base = computed(() => `/v1/agent-runs/${encodeURIComponent(props.run.fullId)}`);
const mismatch = computed(() => report.value?.notes.filter((item) => /^(ATENÇÃO|ATTENTION)|não bate|does not match/.test(item)) ?? []);
const claims = computed(() => report.value?.agentClaims ?? null);
const handoffTargets = computed(() => Object.entries(props.availableAgents)
  .filter(([agent, available]) => available && agent !== props.run.agent)
  .map(([agent]) => ({ agent, label: ({ claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" } as Record<string, string>)[agent] ?? agent })));

function editDecisionMemory(index: number, decision: string) {
  memoryDrafts.value[index] ??= { title: t("runs.decisionTitle", { task: props.run.task }).slice(0, 120), content: decision };
}

async function saveDecisionMemory(index: number) {
  const draft = memoryDrafts.value[index];
  if (!draft || busy.value) return;
  const accepted = await confirmDialog({ title: t("runs.saveDecisionTitle"), message: t("runs.saveDecisionMessage"), confirmLabel: t("memories.save") });
  if (!accepted) return;
  busy.value = true;
  error.value = "";
  try {
    await request("/v1/memories", { method: "POST", body: JSON.stringify({ category: "decision", title: draft.title.trim(), content: draft.content.trim() }) });
    savedMemories.value[index] = t("runs.memorySaved");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("runs.saveDecisionFailed");
  } finally { busy.value = false; }
}

async function loadReport() {
  try {
    report.value = agentRunReportSchema.parse(await request<unknown>(`${base.value}/report`));
    error.value = "";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("runs.reportFailed");
  }
}

async function toggleDiff(path: string) {
  if (openPath.value === path) { openPath.value = ""; return; }
  openPath.value = path;
  if (diffs.value[path] && !active.value) return;
  try {
    const diff = agentRunDiffSchema.parse(await request<unknown>(`${base.value}/diff?path=${encodeURIComponent(path)}`));
    diffs.value = { ...diffs.value, [path]: { text: diff.diff, truncated: diff.truncated } };
  } catch (cause) {
    diffs.value = { ...diffs.value, [path]: { text: cause instanceof Error ? cause.message : t("runs.noDiff"), truncated: false } };
  }
}

async function post(path: string, body: Record<string, unknown>, fallback: string) {
  busy.value = true;
  error.value = "";
  try {
    return await request<unknown>(`${base.value}/${path}`, { method: "POST", body: JSON.stringify(body) });
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : fallback;
    return null;
  } finally {
    busy.value = false;
  }
}

async function sendFeedback() {
  const text = feedback.value.trim();
  if (!text || busy.value) return;
  if (await post("feedback", { text }, t("runs.feedbackFailed"))) {
    feedback.value = "";
    note.value = t("runs.feedbackSent");
  }
}

async function handoff() {
  if (!handoffAgent.value || busy.value) return;
  const raw = await post("handoff", { agent: handoffAgent.value }, t("runs.handoffFailed"));
  if (!raw) return;
  const result = raw as { run?: { agent?: string; id?: string }; terminalId?: string; warnings?: string[] };
  note.value = t("runs.handoffStarted", { agent: result.run?.agent ?? handoffAgent.value, id: result.run?.id ?? "?", warnings: result.warnings?.length ? ` ${result.warnings.join(" ")}` : "" });
  if (result.terminalId) emit("handedOff", result.terminalId);
  emit("changed");
}

async function answer(choice: "approve" | "allow_session" | "deny") {
  if (busy.value) return;
  const seen = props.run.promptExcerpt ?? "";
  if (!seen) { error.value = t("runs.promptUnreadable"); return; }
  const confirmText = (props.run.destructivePrompt || props.run.commitRequest) && choice !== "deny" ? approveWord.value.trim() : undefined;
  if (await post("answer", { choice, seen, ...(confirmText ? { confirmText } : {}) }, t("agents.answerFailed"))) {
    approveWord.value = "";
    note.value = choice === "deny" ? t("runs.denied")
      : choice === "allow_session" ? t("runs.commitAllowed")
      : t("runs.approved");
    void loadReport();
    emit("changed");
  }
}

async function decide(decision: "accepted" | "discarded") {
  if (busy.value) return;
  if (decision === "discarded") {
    const confirmed = await confirmDialog({
      title: t("runs.discardTitle"),
      message: isolated.value
        ? t("runs.discardIsolated")
        : t("runs.discardShared"),
      confirmLabel: t("runs.discard"),
      danger: true
    });
    if (!confirmed) return;
  }
  const message = commitMessage.value.trim();
  const raw = await post("review", { decision, confirm: decision === "discarded", ...(decision === "accepted" && isolated.value && message ? { commitMessage: message } : {}) }, t("runs.reviewFailed"));
  if (!raw) return;
  const { outcome } = agentRunReviewResponseSchema.parse(raw);
  if (outcome.decision === "accepted") {
    note.value = outcome.committed
      ? t("runs.acceptedCommit", { commit: outcome.committed.commit, branch: outcome.committed.branch, mergeCommand: outcome.committed.mergeCommand })
      : outcome.branch ? t("runs.acceptedBranch", { branch: outcome.branch, path: outcome.worktreePath ?? "" }) : t("runs.acceptedTree");
  } else {
    const skipped = outcome.result?.skipped.length ?? 0;
    note.value = t("runs.discardedNote", { backup: outcome.result?.backupDir ? t("runs.backupAt", { path: outcome.result.backupDir }) : "", skipped: skipped ? t("runs.skippedFiles", { count: skipped }) : "" });
  }
  emit("changed");
  await loadReport();
}

const isNewFile = (path: string) => (diffs.value[path]?.text ?? "").startsWith("novo arquivo");

async function discardHunk(path: string, index: number) {
  if (busy.value) return;
  const confirmed = await confirmDialog({
    title: t("runs.discardHunkTitle"),
    message: t("runs.discardHunkMessage", { index: index + 1, path }),
    confirmLabel: t("runs.discardHunk"),
    danger: true
  });
  if (!confirmed) return;
  if (await post("discard-hunk", { path, index }, t("runs.discardHunkFailed"))) {
    note.value = t("runs.hunkDiscarded", { index: index + 1, path });
    const { [path]: _gone, ...rest } = diffs.value;
    diffs.value = rest;
    openPath.value = "";
    await loadReport();
  }
}

async function applyConflictResolution() {
  if (busy.value) return;
  const confirmed = await confirmDialog({
    title: t("runs.applyTitle"),
    message: t("runs.applyMessage"),
    confirmLabel: t("runs.applyFiles")
  });
  if (!confirmed) return;
  const result = await post("apply-conflicts", {}, t("runs.applyFailed"));
  if (!result) return;
  const value = result as { applied?: string[]; backupDir?: string };
  note.value = t("runs.applied", { files: (value.applied ?? []).join(", "), path: value.backupDir ?? t("runs.localFolder") });
  emit("changed");
}

async function requestMerge() {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await request<unknown>(`/v1/tools/agent.run_merge/request-confirmation`, {
      method: "POST",
      body: JSON.stringify({ description: t("runs.mergeRequest", { branch: props.run.branch ?? "", project: props.run.project }), input: { id: props.run.fullId } })
    });
    note.value = t("runs.mergeRequested");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("runs.mergeFailed");
  } finally {
    busy.value = false;
  }
}

async function release() {
  if (await post("release", {}, t("runs.releaseFailed"))) {
    note.value = t("runs.released", { branch: props.run.branch ?? "" });
    emit("changed");
  }
}

function schedule() {
  if (timer !== undefined) window.clearInterval(timer);
  timer = window.setInterval(() => { if (!document.hidden && active.value) void loadReport(); }, 5000);
}

watch(() => props.run.fullId, () => { report.value = null; diffs.value = {}; openPath.value = ""; note.value = ""; void loadReport(); });
watch(() => props.run.state, () => { void loadReport(); });
onMounted(() => { void loadReport(); schedule(); });
onUnmounted(() => { if (timer !== undefined) window.clearInterval(timer); });
</script>

<template>
  <section class="run-review" :class="{ attention: needsAnswer(run) }" :aria-label="t('runs.reviewLabel')">
    <header>
      <b>{{ t("runs.review") }}</b>
      <span class="state">{{ t(runStateText[run.state]) }}</span>
      <span v-if="isolated" class="badge" :title="run.worktreePath ?? ''"><i class="icon-[lucide--git-branch]" /> {{ run.branch }}</span>
      <span v-if="run.autonomy === 'auto'" class="badge">auto</span>
      <span v-if="run.handoffFrom" class="badge">{{ t("runs.continuation") }}</span>
      <span v-if="run.commitApprovalSession" class="badge">{{ t("runs.commitsAllowed") }}</span>
      <span v-if="reviewed" class="badge done">{{ reviewed.decision === 'accepted' ? t("runs.accepted") : t("runs.discarded") }}</span>
      <label class="split-toggle"><input v-model="splitView" type="checkbox" /> {{ t("runs.sideBySide") }}</label>
    </header>

    <div v-if="run.limitReached && !reviewed" class="handoff">
      <p><i class="icon-[lucide--arrow-left-right]" /> {{ t("runs.limitReached") }}</p>
      <div v-if="!run.handoffTo" class="actions">
        <select v-model="handoffAgent" class="select" :aria-label="t('runs.continueOther')">
          <option value="">{{ t("runs.continueOtherOption") }}</option>
          <option v-for="target in handoffTargets" :key="target.agent" :value="target.agent">{{ target.label }}</option>
        </select>
        <button class="panel-action primary-action" type="button" :disabled="busy || !handoffAgent" @click="handoff"><i class="icon-[lucide--play]" /> {{ t("git.continue") }}</button>
      </div>
      <p v-if="handoffAgent === 'agy'" class="danger-note">{{ t("runs.antigravityWarning") }}</p>
      <p v-if="run.handoffTo" class="empty">{{ t("runs.handedOff") }}</p>
    </div>

    <div v-if="needsAnswer(run)" class="ask">
      <p><i class="icon-[lucide--hand]" /> {{ t("runs.asking") }}</p>
      <pre class="prompt-excerpt" :class="{ danger: run.destructivePrompt }">{{ run.promptExcerpt }}</pre>
      <p v-if="run.commitRequest" class="danger-note"><i class="icon-[lucide--git-commit-horizontal]" /> {{ t("runs.commitAskBefore") }} <b>{{ requiredWord }}</b> {{ t("runs.commitAskAfter") }}</p>
      <p v-else-if="run.destructivePrompt" class="danger-note"><i class="icon-[lucide--triangle-alert]" /> {{ t("runs.destructiveAsk") }} <b>{{ requiredWord }}</b>.</p>
      <input v-if="run.destructivePrompt || run.commitRequest" v-model="approveWord" type="text" :placeholder="requiredWord" :aria-label="run.commitRequest ? t('runs.typeCommit') : t('runs.typeApprove')" />
      <div class="actions">
        <button class="panel-action primary-action" type="button" :disabled="busy || ((run.destructivePrompt === true || run.commitRequest === true) && approveWord.trim() !== requiredWord)" :title="t('runs.sendsEnter')" @click="answer('approve')"><i class="icon-[lucide--check]" /> {{ run.commitRequest ? t("runs.allowNow") : t("common.approve") }}</button>
        <button v-if="run.commitRequest" class="panel-action" type="button" :disabled="busy || approveWord.trim() !== requiredWord" :title="t('runs.allowSessionHint')" @click="answer('allow_session')"><i class="icon-[lucide--check-check]" /> {{ t("runs.allowSession") }}</button>
        <button class="panel-action" type="button" :disabled="busy" :title="t('runs.sendsEsc')" @click="answer('deny')"><i class="icon-[lucide--x]" /> {{ t("agents.deny") }}</button>
      </div>
    </div>

    <div v-if="run.conflictResolution && reviewed?.decision === 'accepted' && !run.conflictsApplied" class="handoff">
      <p><i class="icon-[lucide--git-merge]" /> {{ t("runs.resolutionReady") }}</p>
      <button class="panel-action primary-action" type="button" :disabled="busy" @click="applyConflictResolution"><i class="icon-[lucide--copy]" /> {{ t("runs.applyResolution") }}</button>
    </div>
    <p v-else-if="run.inputHint === 'stalled' || run.inputHint === 'turn_done'" class="ask muted">{{ run.stateReason }}</p>

    <ul v-if="files.length" class="files">
      <li v-for="file in files" :key="file.path">
        <button type="button" class="file-row" :class="{ open: openPath === file.path }" @click="toggleDiff(file.path)">
          <i :class="openPath === file.path ? 'icon-[lucide--chevron-down]' : 'icon-[lucide--chevron-right]'" />
          <span class="path">{{ file.path }}</span>
          <small v-if="file.preexisting" class="pre" :title="t('runs.preexistingHint')">{{ t("runs.preexisting") }}</small>
          <small v-if="file.added !== null" class="plus">+{{ file.added }}</small>
          <small v-if="file.deleted !== null" class="minus">−{{ file.deleted }}</small>
        </button>
        <DiffView v-if="openPath === file.path && diffs[file.path]" :path="file.path" :can-discard="!active && !reviewed && !file.preexisting && !isNewFile(file.path)" @discard-hunk="discardHunk(file.path, $event)" :text="diffs[file.path]!.text" :truncated="diffs[file.path]!.truncated" :split="splitView" />
        <p v-else-if="openPath === file.path" class="empty">{{ t("common.loadingLower") }}</p>
      </li>
    </ul>
    <p v-else-if="report" class="empty">{{ t("runs.noFileChanges") }}</p>

    <ul v-if="mismatch.length" class="warnings"><li v-for="item in mismatch" :key="item">{{ item }}</li></ul>

    <section v-if="claims" class="claims" :aria-label="t('runs.claimsLabel')">
      <h4>{{ t("runs.claims") }} <small>{{ t("runs.claimsHint") }}</small></h4>
      <ul v-if="claims.checks.length"><li v-for="check in claims.checks" :key="check.command"><code>{{ check.command }}</code> → {{ check.result }}</li></ul>
      <p v-else class="empty">{{ t("runs.noClaims") }}</p>
      <ul v-if="claims.failures.length" class="warnings"><li v-for="failure in claims.failures" :key="failure">{{ failure }}</li></ul>
      <ul v-if="claims.decisions.length"><li v-for="(decision, index) in claims.decisions" :key="`${index}-${decision}`">
        {{ decision }}
        <button v-if="!active && reviewed?.decision === 'accepted' && !savedMemories[index] && !memoryDrafts[index]" class="panel-action memory-propose" type="button" @click="editDecisionMemory(index, decision)">{{ t("runs.proposeMemory") }}</button>
        <div v-if="memoryDrafts[index] && !savedMemories[index]" class="memory-draft">
          <input v-model="memoryDrafts[index]!.title" maxlength="120" :aria-label="t('runs.proposedTitle')" />
          <textarea v-model="memoryDrafts[index]!.content" maxlength="10000" rows="2" :aria-label="t('runs.proposedContent')" />
          <button class="panel-action primary-action" type="button" :disabled="busy || !memoryDrafts[index]!.title.trim() || !memoryDrafts[index]!.content.trim()" @click="saveDecisionMemory(index)">{{ t("runs.saveMemory") }}</button>
        </div>
        <small v-if="savedMemories[index]" class="memory-saved">{{ savedMemories[index] }}</small>
      </li></ul>
    </section>

    <section v-if="run.checks?.length" class="auto-checks" :aria-label="t('runs.automaticChecks')">
      <h4>{{ t("runs.automaticChecks") }} <small>{{ t("runs.automaticChecksHint") }}</small></h4>
      <ul><li v-for="check in run.checks" :key="check.label" :class="check.timedOut || check.exitCode !== 0 ? 'fail' : 'ok'"><i :class="check.timedOut || check.exitCode !== 0 ? 'icon-[lucide--x]' : 'icon-[lucide--check]'" /> {{ check.label }}<small v-if="check.timedOut">{{ t("runs.timedOutSuffix") }}</small><small v-else-if="check.exitCode !== 0">{{ t("runs.exitSuffix", { code: check.exitCode ?? '?' }) }}</small></li></ul>
    </section>
    <AgentRunChecks v-if="!active" :run-id="run.fullId" :disabled="busy" />

    <form v-if="active" class="feedback" @submit.prevent="sendFeedback">
      <input v-model="feedback" type="text" maxlength="2000" :placeholder="t('runs.askAdjustment')" :disabled="busy" :aria-label="t('runs.askAdjustmentLabel')" />
      <button class="panel-action" type="submit" :disabled="busy || !feedback.trim()">{{ t("common.send") }}</button>
    </form>

    <div v-if="!active && !reviewed" class="decision">
      <input v-if="isolated" v-model="commitMessage" type="text" maxlength="300" :placeholder="t('runs.commitPlaceholder')" :aria-label="t('runs.commitLabel')" />
      <div class="actions">
        <button class="panel-action primary-action" type="button" :disabled="busy" @click="decide('accepted')"><i class="icon-[lucide--check]" /> {{ isolated && commitMessage.trim() ? t("runs.acceptAndCommit") : t("runs.accept") }}</button>
        <button class="panel-action" type="button" :disabled="busy" @click="decide('discarded')"><i class="icon-[lucide--trash-2]" /> {{ t("runs.discardEllipsis") }}</button>
      </div>
    </div>
    <div v-else-if="isolated && reviewed?.decision === 'accepted' && !active" class="actions">
      <button v-if="!run.mergedAt" class="panel-action primary-action" type="button" :disabled="busy" :title="t('runs.mergeHint')" @click="requestMerge"><i class="icon-[lucide--git-merge]" /> {{ t("runs.merge") }}</button>
      <span v-else class="badge done"><i class="icon-[lucide--git-merge]" /> {{ t("runs.merged") }}</span>
      <button class="panel-action" type="button" :disabled="busy" :title="t('runs.releaseHint')" @click="release"><i class="icon-[lucide--folder-minus]" /> {{ t("runs.release") }}</button>
    </div>
    <p v-if="note" class="note">{{ note }}</p>
    <p v-if="error" class="page-error">{{ error }}</p>
  </section>
</template>

<style scoped>
.run-review { display: grid; gap: 14px; margin: 0 0 24px; padding: 18px 0; border-top: 1px solid var(--text); border-bottom: 1px solid var(--rule); }
.run-review.attention { border-top: 4px solid var(--turn); }
header { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; }
header b { font-size: 17px; font-weight: 600; }
.state { color: var(--accent-soft); }
.badge { display: inline-flex; align-items: center; gap: 6px; color: var(--text-dim); font-size: 14px; }
.badge.done { color: var(--ok); }
.split-toggle { display: inline-flex; align-items: center; gap: 5px; margin-left: auto; color: var(--text-dim); cursor: pointer; }
.ask { display: grid; gap: 10px; margin: 0; color: var(--turn-text); font-weight: 500; }
.handoff { display: grid; gap: 8px; margin: 0; padding: 9px 10px; border-left: 2px solid var(--turn); color: var(--text); }
.handoff p { margin: 0; }
.handoff .actions { align-items: center; }
.ask p { margin: 0; }
.prompt-excerpt { max-height: 220px; margin: 0; padding: 8px 10px; overflow: auto; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); background: var(--bg); color: var(--text); font-family: var(--font-mono); font-size: 13px; white-space: pre-wrap; }
.prompt-excerpt.danger { border-color: var(--danger); }
.danger-note { color: var(--danger); }
.ask input { min-width: 0; flex: 1; }
.ask.muted { color: var(--text-dim); }
.files { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }
.file-row { display: flex; width: 100%; align-items: center; gap: 8px; padding: 5px 6px; border: 0; border-radius: var(--r-xs); color: var(--text-dim); background: transparent; cursor: pointer; font-family: var(--font-mono); font-size: 13px; text-align: left; }
.file-row:hover, .file-row.open { color: var(--text); background: var(--surface-2); }
.file-row i { width: 10px; font-size: 13px; }
.path { min-width: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.plus { color: var(--ok); }
.minus { color: var(--danger); }
.pre { color: var(--warn); }
.warnings { margin: 0; padding-left: 16px; color: var(--warn); }
.claims { display: grid; gap: 4px; }
.claims h4 { margin: 0; color: var(--text); font-size: 15px; font-weight: 600; }
.claims h4 small { color: var(--text-faint); }
.claims ul { margin: 0; padding-left: 16px; color: var(--text-dim); }
.memory-propose { margin-left: 8px; padding: 2px 6px; font-size: 13px; }
.memory-draft { display: grid; gap: 6px; margin: 7px 0; }
.memory-draft input, .memory-draft textarea { width: min(100%, 640px); padding: 6px 8px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); font: inherit; }
.memory-saved { margin-left: 8px; color: var(--ok); }
.claims code { font-family: var(--font-mono); font-size: 13px; }
.auto-checks { display: grid; gap: 4px; }
.auto-checks h4 { margin: 0; color: var(--text); font-size: 15px; font-weight: 600; }
.auto-checks h4 small { color: var(--text-faint); }
.auto-checks ul { margin: 0; padding: 0; list-style: none; font-family: var(--font-mono); font-size: 13px; }
.auto-checks li.ok { color: var(--ok); }
.auto-checks li.fail { color: var(--danger); }
.empty, .note { margin: 0; color: var(--text-dim); }
.feedback { display: flex; gap: 8px; }
.feedback input, .decision input { min-width: 0; flex: 1; }
.decision { display: grid; gap: 8px; }
.actions { display: flex; gap: 8px; }
</style>
