<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import type { ProjectRepo } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { gitFileLetter, gitSyncLabel } from "../../lib/gitWorkspace.js";
import { useGitWorkspace } from "../../composables/useGitWorkspace.js";
import DiffView from "../terminal/DiffView.vue";
import FileTree from "./FileTree.vue";

const props = defineProps<{ projectId: string }>();
const repos = ref<ProjectRepo[]>([]);
const git = useGitWorkspace(() => props.projectId);
const { repo, status, diff, diffSide, message, loading, busy, error, lastCommit, skippedFiles, groups, history, historyHasMore, commitFiles, commitDiff, branches, syncOutput, conflictFile } = git;
const tab = ref<"changes" | "history" | "files">("changes");
const newBranch = ref("");
const openHash = ref("");
const conflictAgent = ref("codex");
const conflictIsolated = ref(true);
const selectedConflict = ref("");
const conflictEdits = ref<Record<string, string>>({});

function openConflict(path: string) {
  selectedConflict.value = selectedConflict.value === path ? "" : path;
  if (selectedConflict.value) void git.loadConflict(path);
}

function editConflictHunk(path: string, index: number, ours: string, theirs: string) {
  const key = `${path}:${index}`;
  conflictEdits.value[key] ??= `${ours}${ours && theirs ? "\n" : ""}${theirs}`;
}

async function resolveConflictHunk(path: string, index: number, choice: "ours" | "theirs" | "custom", content?: string) {
  await git.resolveHunk(path, index, choice, content);
  conflictEdits.value = Object.fromEntries(Object.entries(conflictEdits.value).filter(([key]) => !key.startsWith(`${path}:`)));
}

function showTab(next: "changes" | "history") {
  tab.value = next;
  if (next === "history" && !history.value.length) void git.loadHistory();
}

function openEntry(hash: string) {
  openHash.value = hash;
  void git.openCommit(hash);
}

async function addBranch() {
  const name = newBranch.value.trim();
  if (!name) return;
  await git.createBranch(name);
  if (!error.value) newBranch.value = "";
}

function dateLabel(value: string): string {
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? value : parsed.toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" });
}

async function load() {
  try {
    repos.value = await request<ProjectRepo[]>(`/v1/projects/${encodeURIComponent(props.projectId)}/repos`);
  } catch {
    repos.value = [];
  }
  git.selectRepo(repos.value[0]?.id ?? "");
}

watch(() => props.projectId, () => void load());
onMounted(() => void load());
</script>

<template>
  <section class="detail-section git-panel">
    <div class="detail-section-heading">
      <div><h3><i class="fa-solid fa-code-commit h-icon" aria-hidden="true" />Git</h3><p>Changes, histórico, branches e sincronização por repositório. Precisa do Controle local.</p></div>
      <button class="panel-action" type="button" :disabled="loading || busy" @click="git.reloadAll()"><i class="fa-solid fa-rotate" /> Atualizar</button>
    </div>
    <div class="git-bar">
      <select v-if="repos.length" :value="repo" aria-label="Repositório" @change="git.selectRepo(($event.target as HTMLSelectElement).value)">
        <option v-for="item in repos" :key="item.id" :value="item.id">{{ item.name }}</option>
      </select>
      <span v-else class="git-branch">pasta raiz do projeto</span>
      <select v-if="status && !status.detached && branches.length" :value="status.branch ?? ''" aria-label="Branch" :disabled="busy" @change="git.switchBranch(($event.target as HTMLSelectElement).value)">
        <option v-for="item in branches" :key="item.name" :value="item.name">{{ item.name }}</option>
      </select>
      <span v-else-if="status" class="git-branch"><i class="fa-solid fa-code-branch" /> {{ status.detached ? "HEAD solto" : status.branch ?? "sem commits" }}</span>
      <span v-if="status" class="git-branch">{{ gitSyncLabel(status.ahead, status.behind, status.upstream) }}</span>
      <button class="panel-action" type="button" :disabled="busy" @click="git.fetchRemote()"><i class="fa-solid fa-cloud-arrow-down" /> Fetch</button>
      <button class="panel-action" type="button" :disabled="busy || !status?.upstream" @click="git.pull()"><i class="fa-solid fa-arrow-down" /> Pull{{ status?.behind ? ` (${status.behind})` : "" }}</button>
      <button class="panel-action" type="button" :disabled="busy || !status || status.detached || (!!status.upstream && !status.ahead)" @click="git.push()"><i class="fa-solid fa-arrow-up" /> Push{{ status?.ahead ? ` (${status.ahead})` : "" }}</button>
    </div>
    <div v-if="status?.operation" class="git-recovery">
      <strong>{{ status.operation === "merge" ? "Merge" : status.operation === "rebase" ? "Rebase" : status.operation }} em andamento</strong>
      <span>Resolva os arquivos em conflito e escolha como concluir.</span>
      <button class="panel-action primary-action" type="button" :disabled="busy || !!groups.conflicts.length" @click="git.continueOperation()"><i class="fa-solid fa-check" /> Continuar</button>
      <button class="panel-action" type="button" :disabled="busy" @click="git.abortOperation()"><i class="fa-solid fa-xmark" /> Abortar</button>
    </div>
    <div v-if="status?.files.length && !status.operation" class="git-bar git-recovery-actions">
      <button class="panel-action" type="button" :disabled="busy" @click="git.stash()"><i class="fa-solid fa-box-archive" /> Stash</button>
      <button class="panel-action danger-action" type="button" :disabled="busy" @click="git.discard()"><i class="fa-solid fa-trash" /> Descartar mudanças…</button>
    </div>
    <form class="git-bar" @submit.prevent="addBranch">
      <input v-model="newBranch" type="text" maxlength="200" placeholder="nova branch (feat/…)" aria-label="Nome da nova branch" />
      <button class="panel-action" type="submit" :disabled="busy || !newBranch.trim()"><i class="fa-solid fa-plus" /> Criar branch</button>
    </form>
    <div class="git-tabs" role="tablist">
      <button type="button" role="tab" :aria-selected="tab === 'changes'" :class="{ on: tab === 'changes' }" @click="showTab('changes')">Changes</button>
      <button type="button" role="tab" :aria-selected="tab === 'history'" :class="{ on: tab === 'history' }" @click="showTab('history')">History</button>
      <button type="button" role="tab" :aria-selected="tab === 'files'" :class="{ on: tab === 'files' }" @click="tab = 'files'">Arquivos</button>
    </div>
    <p v-if="syncOutput" class="empty-hint git-sync">{{ syncOutput }}</p>
    <p v-if="error" class="form-error">{{ error }}</p>
    <p v-if="skippedFiles.length" class="empty-hint">Arquivos secretos ignorados no stage-all: {{ skippedFiles.join(", ") }}</p>
    <template v-if="status && tab === 'changes'">
      <p v-if="!status.files.length" class="empty-hint">Nenhuma mudança para commitar.</p>
      <div v-if="groups.conflicts.length" class="git-group">
        <h4>Conflitos ({{ groups.conflicts.length }})</h4>
        <div v-for="file in groups.conflicts" :key="`c-${file.path}`" class="git-row conflict">
          <button class="git-open" type="button" @click="openConflict(file.path)"><span class="git-letter">!</span><span class="git-path">{{ file.path }}</span></button>
        </div>
        <div v-if="conflictFile && conflictFile.path === selectedConflict" class="conflict-hunks">
          <article v-for="hunk in conflictFile.hunks" :key="`${conflictFile.path}-${hunk.index}`" class="conflict-hunk">
            <h5>Trecho {{ hunk.index + 1 }}</h5>
            <div class="conflict-sides">
              <div><b>Nosso lado</b><pre>{{ hunk.ours || '(vazio)' }}</pre><button class="panel-action" type="button" :disabled="busy" @click="resolveConflictHunk(conflictFile.path, hunk.index, 'ours')">Usar nosso lado</button></div>
              <div><b>Lado deles</b><pre>{{ hunk.theirs || '(vazio)' }}</pre><button class="panel-action" type="button" :disabled="busy" @click="resolveConflictHunk(conflictFile.path, hunk.index, 'theirs')">Usar lado deles</button></div>
            </div>
            <button v-if="conflictEdits[`${conflictFile.path}:${hunk.index}`] === undefined" class="panel-action" type="button" @click="editConflictHunk(conflictFile.path, hunk.index, hunk.ours, hunk.theirs)"><i class="fa-solid fa-pen" /> Editar este trecho</button>
            <div v-else class="conflict-custom">
              <label :for="`conflict-edit-${hunk.index}`">Resultado deste trecho</label>
              <textarea :id="`conflict-edit-${hunk.index}`" v-model="conflictEdits[`${conflictFile.path}:${hunk.index}`]" rows="8" />
              <button class="panel-action primary-action" type="button" :disabled="busy" @click="resolveConflictHunk(conflictFile.path, hunk.index, 'custom', conflictEdits[`${conflictFile.path}:${hunk.index}`])">Salvar resolução</button>
            </div>
          </article>
          <p v-if="!conflictFile.hunks.length" class="empty-hint">Não encontrei marcadores padrão neste arquivo. Edite-o no seu editor e atualize o Git.</p>
        </div>
        <div class="git-bar git-resolver">
          <select v-model="conflictAgent" aria-label="Agente para resolver conflitos" :disabled="busy">
            <option value="claude">Claude Code</option><option value="codex">Codex</option><option value="opencode">OpenCode</option><option value="agy">Antigravity</option>
          </select>
          <label><input v-model="conflictIsolated" type="checkbox" /> Worktree isolado</label>
          <button class="panel-action" type="button" :disabled="busy" @click="git.resolveWithAgent(conflictAgent, conflictIsolated)"><i class="fa-solid fa-wand-magic-sparkles" /> Resolver conflitos</button>
          <small>O agente recebe os arquivos em conflito. No modo isolado, revise e aceite as mudanças antes de aplicá-las à operação atual.</small>
        </div>
      </div>
      <div v-if="groups.staged.length" class="git-group">
        <h4>Em stage ({{ groups.staged.length }}) <button class="icon-button" type="button" :disabled="busy" title="Tirar tudo do stage" @click="git.unstage([])"><i class="fa-solid fa-minus" /></button></h4>
        <div v-for="file in groups.staged" :key="`s-${file.path}`" class="git-row">
          <button class="git-open" type="button" @click="git.select(file.path, 'staged')"><span class="git-letter">{{ gitFileLetter(file, "staged") }}</span><span class="git-path">{{ file.path }}</span></button>
          <button class="icon-button" type="button" :disabled="busy" :aria-label="`Tirar ${file.path} do stage`" @click="git.unstage([file.path])"><i class="fa-solid fa-minus" /></button>
        </div>
      </div>
      <div v-if="groups.changes.length" class="git-group">
        <h4>Mudanças ({{ groups.changes.length }}) <button class="icon-button" type="button" :disabled="busy" title="Adicionar tudo ao stage" @click="git.stage([])"><i class="fa-solid fa-plus" /></button></h4>
        <div v-for="file in groups.changes" :key="`w-${file.path}`" class="git-row">
          <button class="git-open" type="button" @click="git.select(file.path, 'changes')"><span class="git-letter">{{ gitFileLetter(file, "changes") }}</span><span class="git-path">{{ file.path }}</span></button>
          <button class="icon-button" type="button" :disabled="busy" :aria-label="`Adicionar ${file.path} ao stage`" @click="git.stage([file.path])"><i class="fa-solid fa-plus" /></button>
        </div>
      </div>
      <p v-if="status.truncated" class="empty-hint">Lista cortada nos primeiros 2000 arquivos.</p>
      <DiffView v-if="diff" :text="diff.diff" :truncated="diff.truncated" :split="false" :path="diff.path" :aria-label="`Diff de ${diff.path} (${diffSide})`" />
      <form class="git-commit" @submit.prevent="git.commit()">
        <textarea v-model="message" rows="3" maxlength="5000" placeholder="Mensagem de commit (feat: …, fix: …)" aria-label="Mensagem de commit" />
        <button class="panel-action primary-action" type="submit" :disabled="busy || !message.trim() || !groups.staged.length"><i class="fa-solid fa-check" /> Commit ({{ groups.staged.length }})</button>
      </form>
      <p v-if="lastCommit" class="empty-hint">Commit {{ lastCommit.hash }}: {{ lastCommit.summary }}</p>
    </template>
    <template v-if="tab === 'history'">
      <p v-if="!history.length" class="empty-hint">Nenhum commit nesta branch.</p>
      <div v-for="entry in history" :key="entry.hash" class="git-commit-entry">
        <button class="git-open" type="button" :class="{ on: openHash === entry.hash }" @click="openEntry(entry.hash)">
          <span class="git-letter">{{ entry.shortHash }}</span><span class="git-path">{{ entry.subject }}</span><small>{{ entry.author }} · {{ dateLabel(entry.date) }}</small>
        </button>
        <div v-if="openHash === entry.hash && commitFiles && commitFiles.hash === entry.hash" class="git-commit-files">
          <button v-for="file in commitFiles.files" :key="file.path" class="git-open" type="button" @click="git.openCommitFile(entry.hash, file.path)"><span class="git-letter">{{ file.status }}</span><span class="git-path">{{ file.path }}</span></button>
        </div>
      </div>
      <button v-if="historyHasMore" class="panel-action" type="button" @click="git.loadHistory(true)">Carregar mais</button>
      <DiffView v-if="commitDiff" :text="commitDiff.diff" :truncated="commitDiff.truncated" :split="false" :path="commitDiff.path" />
    </template>
    <FileTree v-if="tab === 'files'" :project-id="projectId" :repo="repo" />
  </section>
</template>

<style scoped>
.git-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; margin-bottom: 8px; }
.git-recovery { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin: 8px 0; padding: 10px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); }
.git-recovery > span, .git-resolver small { color: var(--text-dim); font-size: 12px; }
.git-recovery-actions { margin-top: 12px; }
.git-resolver { margin: 8px 0 4px 22px; }
.git-resolver small { flex-basis: 100%; }
.danger-action { color: var(--danger); }
.git-bar select { padding: 4px 8px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-1); font: inherit; }
.git-branch { color: var(--text-dim); font-size: 12px; }
.git-bar input { min-width: 220px; padding: 4px 8px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-1); font: inherit; }
.git-tabs { display: flex; gap: 4px; margin: 8px 0; border-bottom: 1px solid var(--hairline); }
.git-tabs button { padding: 4px 12px; border: 0; border-bottom: 2px solid transparent; color: var(--text-dim); background: transparent; cursor: pointer; font: inherit; }
.git-tabs button.on { border-bottom-color: var(--accent-soft); color: var(--text); }
.git-sync { white-space: pre-wrap; }
.git-open small { margin-left: auto; color: var(--text-faint); white-space: nowrap; }
.git-open.on { background: var(--surface-1); }
.git-commit-files { margin: 0 0 4px 22px; }
.git-group h4 { display: flex; align-items: center; gap: 8px; margin: 10px 0 4px; color: var(--text-dim); font-size: 12px; font-weight: 500; }
.git-row { display: flex; align-items: center; gap: 6px; }
.git-open { display: flex; flex: 1; min-width: 0; align-items: center; gap: 8px; padding: 2px 4px; border: 0; color: var(--text); background: transparent; cursor: pointer; font: inherit; text-align: left; }
.git-open:hover { background: var(--surface-1); }
.git-letter { width: 14px; color: var(--accent-soft); font-family: var(--font-mono); font-size: 11px; }
.git-path { overflow: hidden; font-family: var(--font-mono); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
.conflict .git-letter, .conflict .git-path { color: var(--danger); }
.conflict-hunks { display: grid; gap: 10px; margin: 8px 0 10px 22px; }
.conflict-hunk { padding: 10px; border: 1px solid var(--hairline); border-radius: var(--r-xs); }
.conflict-hunk h5 { margin: 0 0 8px; color: var(--text-dim); font-size: 12px; }
.conflict-sides { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.conflict-sides > div { display: grid; justify-items: start; gap: 6px; min-width: 0; }
.conflict-sides pre { max-height: 240px; overflow: auto; width: 100%; margin: 0; padding: 8px; border-radius: var(--r-xs); background: var(--surface-1); font: 11px/1.5 var(--font-mono); white-space: pre-wrap; }
.conflict-custom { display: grid; gap: 6px; margin-top: 8px; }
.conflict-custom textarea { width: 100%; padding: 8px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-1); font: 12px/1.5 var(--font-mono); }
.git-commit { display: grid; gap: 6px; margin-top: 10px; }
.git-commit textarea { padding: 6px 8px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-1); font: inherit; resize: vertical; }
</style>
