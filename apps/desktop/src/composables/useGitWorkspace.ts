import { computed, ref } from "vue";
import {
  gitBranchesSchema,
  gitCommitFilesSchema,
  gitCommitSchema,
  gitDiffSchema,
  gitLogSchema,
  gitStageResultSchema,
  gitStatusSchema,
  gitSyncResultSchema,
  type GitBranch,
  type GitCommit,
  type GitCommitFiles,
  type GitDiff,
  type GitLogEntry,
  type GitStatus
} from "@lumard/contracts";
import { request } from "../lib/api.js";
import { confirmDialog } from "../lib/confirm.js";
import { groupGitFiles } from "../lib/gitWorkspace.js";

export function useGitWorkspace(projectId: () => string) {
  type ConflictHunk = { index: number; ours: string; theirs: string; base: string | null };
  type ConflictFile = { path: string; hunks: ConflictHunk[] };
  const repo = ref("");
  const status = ref<GitStatus | null>(null);
  const diff = ref<GitDiff | null>(null);
  const diffSide = ref<"staged" | "changes">("changes");
  const message = ref("");
  const loading = ref(false);
  const busy = ref(false);
  const error = ref("");
  const lastCommit = ref<GitCommit | null>(null);
  const skippedFiles = ref<string[]>([]);
  const history = ref<GitLogEntry[]>([]);
  const historyHasMore = ref(false);
  const commitFiles = ref<GitCommitFiles | null>(null);
  const commitDiff = ref<GitDiff | null>(null);
  const branches = ref<GitBranch[]>([]);
  const syncOutput = ref("");
  const conflictFile = ref<ConflictFile | null>(null);
  let refreshSequence = 0;
  let diffSequence = 0;
  let historySequence = 0;
  let branchSequence = 0;

  const groups = computed(() => groupGitFiles(status.value?.files ?? []));
  const base = () => `/v1/projects/${encodeURIComponent(projectId())}/git`;
  const withRepo = (extra: Record<string, unknown> = {}) => JSON.stringify({ ...(repo.value ? { repo: repo.value } : {}), ...extra });

  async function refresh() {
    const sequence = ++refreshSequence;
    const selectedRepo = repo.value;
    const selectedProject = projectId();
    loading.value = true;
    error.value = "";
    try {
      const query = selectedRepo ? `?repo=${encodeURIComponent(selectedRepo)}` : "";
      const result = gitStatusSchema.parse(await request<unknown>(`/v1/projects/${encodeURIComponent(selectedProject)}/git/status${query}`));
      if (sequence !== refreshSequence) return;
      status.value = result;
      if (diff.value && !result.files.some((file) => file.path === diff.value?.path)) diff.value = null;
    } catch (cause) {
      if (sequence !== refreshSequence) return;
      status.value = null;
      error.value = cause instanceof Error ? cause.message : "Falha ao ler o Git.";
    } finally {
      if (sequence === refreshSequence) loading.value = false;
    }
  }

  async function act(run: () => Promise<void>) {
    busy.value = true;
    error.value = "";
    try {
      await run();
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : "Falha na operação de Git.";
    } finally {
      busy.value = false;
    }
    await refresh();
  }

  async function select(path: string, side: "staged" | "changes") {
    const sequence = ++diffSequence;
    const selectedRepo = repo.value;
    const selectedProject = projectId();
    error.value = "";
    diffSide.value = side;
    try {
      const params = new URLSearchParams({ path, staged: String(side === "staged") });
      if (selectedRepo) params.set("repo", selectedRepo);
      const result = gitDiffSchema.parse(await request<unknown>(`/v1/projects/${encodeURIComponent(selectedProject)}/git/diff?${params.toString()}`));
      if (sequence === diffSequence) diff.value = result;
    } catch (cause) {
      if (sequence !== diffSequence) return;
      diff.value = null;
      error.value = cause instanceof Error ? cause.message : "Falha ao ler o diff.";
    }
  }

  const stage = (paths: string[]) => act(async () => {
    const result = gitStageResultSchema.parse(await request<unknown>(`${base()}/stage`, { method: "POST", body: withRepo({ paths }) }));
    skippedFiles.value = result.skipped;
  });
  const unstage = (paths: string[]) => act(async () => { await request(`${base()}/unstage`, { method: "POST", body: withRepo({ paths }) }); });

  const commit = () => act(async () => {
    lastCommit.value = gitCommitSchema.parse(await request<unknown>(`${base()}/commit`, { method: "POST", body: withRepo({ message: message.value }) }));
    message.value = "";
    diff.value = null;
  });

  const scoped = (extra: Record<string, string> = {}) => {
    const params = new URLSearchParams(extra);
    if (repo.value) params.set("repo", repo.value);
    const text = params.toString();
    return text ? `?${text}` : "";
  };

  async function loadHistory(more = false) {
    const sequence = ++historySequence;
    const skip = more ? history.value.length : 0;
    error.value = "";
    try {
      const page = gitLogSchema.parse(await request<unknown>(`${base()}/log${scoped({ skip: String(skip), limit: "30" })}`));
      if (sequence !== historySequence) return;
      history.value = more ? [...history.value, ...page.entries] : page.entries;
      historyHasMore.value = page.hasMore;
    } catch (cause) {
      if (sequence !== historySequence) return;
      error.value = cause instanceof Error ? cause.message : "Falha ao ler o histórico.";
    }
  }

  async function openCommit(hash: string) {
    const sequence = ++diffSequence;
    commitDiff.value = null;
    error.value = "";
    try {
      const files = gitCommitFilesSchema.parse(await request<unknown>(`${base()}/commit-detail${scoped({ hash })}`));
      if (sequence === diffSequence) commitFiles.value = files;
    } catch (cause) {
      if (sequence !== diffSequence) return;
      commitFiles.value = null;
      error.value = cause instanceof Error ? cause.message : "Falha ao ler o commit.";
    }
  }

  async function openCommitFile(hash: string, path: string) {
    const sequence = ++diffSequence;
    error.value = "";
    try {
      const result = gitDiffSchema.parse(await request<unknown>(`${base()}/commit-detail${scoped({ hash, path })}`));
      if (sequence === diffSequence) commitDiff.value = result;
    } catch (cause) {
      if (sequence !== diffSequence) return;
      commitDiff.value = null;
      error.value = cause instanceof Error ? cause.message : "Falha ao ler o diff do commit.";
    }
  }

  async function loadBranches() {
    const sequence = ++branchSequence;
    try {
      const result = gitBranchesSchema.parse(await request<unknown>(`${base()}/branches${scoped()}`));
      if (sequence === branchSequence) branches.value = result.branches;
    } catch {
      if (sequence === branchSequence) branches.value = [];
    }
  }

  async function reloadAll() {
    await Promise.all([refresh(), loadBranches()]);
    if (history.value.length) await loadHistory();
  }

  const switchBranch = (name: string) => act(async () => {
    await request(`${base()}/switch`, { method: "POST", body: withRepo({ name }) });
    diff.value = null;
    history.value = [];
    commitFiles.value = null;
    commitDiff.value = null;
    await loadBranches();
  });

  const createBranch = (name: string) => act(async () => {
    await request(`${base()}/branch`, { method: "POST", body: withRepo({ name }) });
    await loadBranches();
  });

  const fetchRemote = () => act(async () => {
    syncOutput.value = gitSyncResultSchema.parse(await request<unknown>(`${base()}/fetch`, { method: "POST", body: withRepo() })).output;
  });

  async function confirmedSync(action: "pull" | "push", title: string, message: string) {
    const accepted = await confirmDialog({ title, message, confirmLabel: title });
    if (!accepted) return;
    await act(async () => {
      syncOutput.value = gitSyncResultSchema.parse(await request<unknown>(`${base()}/${action}`, { method: "POST", body: withRepo({ confirm: true }) })).output;
      await loadBranches();
    });
  }

  const pull = () => confirmedSync("pull", "Pull", "Atualizar a branch atual com o remoto? Só avança (fast-forward); se divergiu, nada é alterado.");
  const push = () => confirmedSync("push", "Push", "Enviar os commits da branch atual para o remoto? Nunca é forçado.");

  async function confirmedAction(path: string, title: string, description: string, label = title) {
    const accepted = await confirmDialog({ title, message: description, confirmLabel: label });
    if (!accepted) return;
    await act(async () => {
      const result = gitSyncResultSchema.parse(await request<unknown>(`${base()}/${path}`, { method: "POST", body: withRepo({ confirm: true }) }));
      syncOutput.value = result.output;
    });
  }

  const continueOperation = () => confirmedAction("continue", "Continuar operação", "O Git vai finalizar o merge/rebase com os arquivos resolvidos. Revise os conflitos antes de confirmar.");
  const abortOperation = () => confirmedAction("abort", "Abortar operação", "O Git vai desfazer o merge/rebase em andamento e restaurar o estado anterior.");
  const stash = () => confirmedAction("stash", "Guardar mudanças", "Guardar mudanças staged, unstaged e arquivos novos em um stash local?");
  const discard = () => confirmedAction("discard", "Descartar mudanças", "Descartar todas as mudanças da árvore e arquivos novos? Antes, o Lumard salva um patch e cópias dos arquivos em ~/.local/share/lumard/discarded/.", "Descartar");

  async function loadConflict(path: string) {
    try {
      const result = await request<ConflictFile>(`${base()}/conflicts${scoped({ path })}`);
      conflictFile.value = result;
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : "Não foi possível ler os trechos em conflito.";
      conflictFile.value = null;
    }
  }

  async function resolveHunk(path: string, index: number, choice: "ours" | "theirs" | "custom", content?: string) {
    const selected = choice === "ours" ? "nosso lado" : choice === "theirs" ? "lado deles" : "texto editado";
    const accepted = await confirmDialog({
      title: "Resolver trecho de conflito?",
      message: `O trecho ${index + 1} de ${path} será substituído por ${selected}. O arquivo atual será salvo em backup.`,
      confirmLabel: "Resolver trecho"
    });
    if (!accepted) return;
    await act(async () => {
      const result = await request<{ output: string }>(`${base()}/conflicts/resolve-hunk`, {
        method: "POST", body: withRepo({ path, index, choice, ...(content !== undefined ? { content } : {}) })
      });
      syncOutput.value = result.output;
      if (conflictFile.value?.path === path) await loadConflict(path);
    });
  }

  async function resolveWithAgent(agent: string, isolated = true) {
    if (agent === "agy") {
      const accepted = await confirmDialog({ title: "Antigravity", message: "Antigravity inicia com --dangerously-skip-permissions. Ele pode executar comandos sem pedir aprovação. Quer iniciar a resolução dos conflitos?", confirmLabel: "Iniciar Antigravity" });
      if (!accepted) return;
    }
    await act(async () => {
      const result = await request<Record<string, unknown>>(`${base()}/resolve-agent`, { method: "POST", body: withRepo({ agent, isolated }) });
      syncOutput.value = `Agente iniciado ${isolated ? "em worktree isolado" : "no repositório atual"} para resolver os conflitos. ${String(result.summary ?? "")}`.trim();
    });
  }

  function selectRepo(next: string) {
    refreshSequence++;
    diffSequence++;
    historySequence++;
    branchSequence++;
    repo.value = next;
    status.value = null;
    diff.value = null;
    lastCommit.value = null;
    skippedFiles.value = [];
    history.value = [];
    historyHasMore.value = false;
    commitFiles.value = null;
    commitDiff.value = null;
    branches.value = [];
    conflictFile.value = null;
    syncOutput.value = "";
    void refresh();
    void loadBranches();
  }

  return {
    repo, status, diff, diffSide, message, loading, busy, error, lastCommit, skippedFiles, groups,
    history, historyHasMore, commitFiles, commitDiff, branches, syncOutput,
    refresh, reloadAll, select, stage, unstage, commit, selectRepo,
    loadHistory, openCommit, openCommitFile, switchBranch, createBranch, fetchRemote, pull, push,
    continueOperation, abortOperation, stash, discard, resolveWithAgent, conflictFile, loadConflict, resolveHunk
  };
}
