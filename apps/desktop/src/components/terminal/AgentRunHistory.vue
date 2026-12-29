<script setup lang="ts">
import { intlLocale, t } from "../../i18n/index.js";
import { ref } from "vue";
import { agentRunsResponseSchema, type AgentRun } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { formatBytes, runStateText } from "../../lib/agentReview.js";

const emit = defineEmits<{ view: [run: AgentRun] }>();

interface Orphans { worktrees: Array<{ path: string; branch: string | null; sizeBytes: number }>; sessions: string[] }

const runs = ref<AgentRun[]>([]);
const orphans = ref<Orphans>({ worktrees: [], sessions: [] });
const error = ref("");
const note = ref("");

async function load() {
  try {
    runs.value = agentRunsResponseSchema.parse(await request<unknown>("/v1/agent-runs?limit=50")).runs;
    orphans.value = await request<Orphans>("/v1/agent-runs/orphans");
    error.value = "";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("agentHistory.historyLoadFailed");
  }
}

async function clean(kind: "worktree" | "session", target: string, label: string) {
  const confirmed = await confirmDialog({
    title: t("runs.cleanTitle"),
    message: kind === "worktree" ? t("runs.cleanWorktree", { label }) : t("runs.cleanSession", { label }),
    confirmLabel: t("runs.clean"),
    danger: true
  });
  if (!confirmed) return;
  try {
    await request<unknown>("/v1/agent-runs/orphans/clean", { method: "POST", body: JSON.stringify({ kind, target }) });
    note.value = t("runs.cleaned");
    await load();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("runs.cleanFailed");
  }
}

const when = (value: string) => new Date(value).toLocaleString(intlLocale.value, { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
</script>

<template>
  <details class="history" @toggle="($event.target as HTMLDetailsElement).open && load()">
    <summary><i class="icon-[lucide--history]" /> {{ t("runs.historyTitle") }} <i class="summary-chevron icon-[lucide--chevron-right]" /></summary>
    <div class="body">
      <ul v-if="runs.length" class="runs">
        <li v-for="run in runs" :key="run.fullId">
          <button type="button" @click="emit('view', run)">
            <span class="when">{{ when(run.startedAt) }}</span>
            <span class="agent">{{ run.agent }}</span>
            <span class="task">{{ run.task }}</span>
            <small class="state">{{ t(runStateText[run.state]) }}{{ run.review ? ` · ${run.review.decision === 'accepted' ? t("runs.accepted") : t("runs.discarded")}` : '' }}</small>
          </button>
        </li>
      </ul>
      <p v-else class="empty">{{ t("runs.noDelegations") }}</p>

      <section v-if="orphans.worktrees.length || orphans.sessions.length" class="orphans">
        <h4>{{ t("runs.orphans") }}</h4>
        <ul>
          <li v-for="item in orphans.worktrees" :key="item.path">
            <code>{{ item.path }}</code> <small>{{ item.branch ?? t("runs.noLumardBranch") }} · {{ formatBytes(item.sizeBytes) }}</small>
            <button class="panel-action" type="button" @click="clean('worktree', item.path, item.path)">{{ t("runs.clean") }}</button>
          </li>
          <li v-for="name in orphans.sessions" :key="name">
            <code>{{ name }}</code> <small>{{ t("runs.tmuxSession") }}</small>
            <button class="panel-action" type="button" @click="clean('session', name, name)">{{ t("runs.endSession") }}</button>
          </li>
        </ul>
      </section>
      <p v-if="note" class="empty">{{ note }}</p>
      <p v-if="error" class="page-error">{{ error }}</p>
    </div>
  </details>
</template>

<style scoped>
.history { border-bottom: 1px solid var(--rule); }
summary { padding: 14px 0; font-size: 17px; font-weight: 600; letter-spacing: -.01em; cursor: pointer; }
summary:hover { text-decoration: underline; text-underline-offset: 4px; }
.body { display: grid; gap: 10px; padding: 0 0 20px; }
.runs, .orphans ul { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }
.runs button { display: grid; width: 100%; grid-template-columns: 92px 76px minmax(0, 1fr) auto; align-items: baseline; gap: 10px; padding: 5px 6px; border: 0; border-radius: var(--r-xs); color: var(--text-dim); background: transparent; cursor: pointer; font-size: 14px; text-align: left; }
.runs button:hover { color: var(--text); background: var(--surface-2); }
.task { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.state { color: var(--accent-soft); }
.orphans h4 { margin: 0 0 6px; font-size: 15px; font-weight: 600; }
.orphans li { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
code { font-family: var(--font-mono); font-size: 13px; color: var(--text-dim); }
small { color: var(--text-faint); }
.empty { margin: 0; color: var(--text-dim); }
</style>
