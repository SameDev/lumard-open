<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { DiscoveredRepo, ProjectRepo } from "@lumard/contracts";
import { request } from "../../lib/api.js";

type RepoGitStatus = { branch: string | null; changed: number };
type GitStatusReply = { ok: boolean; data?: { repos?: { repo: string; branch: string | null; changedFiles: string[] }[] } };

const props = defineProps<{ projectId: string; projectPath: string }>();

const repos = ref<ProjectRepo[]>([]);
const discovered = ref<DiscoveredRepo[]>([]);
const selected = ref(new Set<string>());
const discovering = ref(false);
const saving = ref(false);
const error = ref("");
const statuses = ref<Record<string, RepoGitStatus>>({});
const opening = ref("");

const candidates = computed(() => discovered.value.filter((repo) => !repo.alreadyRegistered));

function relativePath(path: string): string {
  return path.startsWith(`${props.projectPath}/`) ? path.slice(props.projectPath.length + 1) : path;
}

async function load() {
  error.value = "";
  try {
    repos.value = await request<ProjectRepo[]>(`/v1/projects/${encodeURIComponent(props.projectId)}/repos`);
    void loadStatuses();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Falha ao carregar repositórios.";
  }
}

async function loadStatuses() {
  statuses.value = {};
  if (!repos.value.length) return;
  try {
    const reply = await request<GitStatusReply>("/v1/tools/git.status/execute", { method: "POST", body: JSON.stringify({ input: { projectId: props.projectId } }) });
    const next: Record<string, RepoGitStatus> = {};
    for (const item of reply.data?.repos ?? []) next[item.repo.split("/").pop() ?? item.repo] = { branch: item.branch, changed: item.changedFiles.length };
    statuses.value = next;
  } catch {
    statuses.value = {};
  }
}

async function openTerminal(repo: ProjectRepo, kind: "shell" | "claude" | "codex") {
  opening.value = `${repo.id}:${kind}`;
  error.value = "";
  try {
    await request("/v1/terminals", { method: "POST", body: JSON.stringify({ kind, projectId: props.projectId, repoId: repo.id }) });
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Falha ao abrir o terminal.";
  } finally {
    opening.value = "";
  }
}

async function discover() {
  discovering.value = true;
  error.value = "";
  try {
    discovered.value = await request<DiscoveredRepo[]>(`/v1/projects/${encodeURIComponent(props.projectId)}/repos/discover`);
    selected.value = new Set(candidates.value.map((repo) => repo.path));
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Falha ao detectar repositórios.";
  } finally {
    discovering.value = false;
  }
}

function toggle(path: string) {
  const next = new Set(selected.value);
  if (next.has(path)) next.delete(path); else next.add(path);
  selected.value = next;
}

async function addSelected() {
  saving.value = true;
  error.value = "";
  try {
    for (const repo of candidates.value.filter((item) => selected.value.has(item.path))) {
      await request(`/v1/projects/${encodeURIComponent(props.projectId)}/repos`, {
        method: "POST",
        body: JSON.stringify({ name: repo.name, path: repo.path, ...(repo.repositoryUrl ? { repositoryUrl: repo.repositoryUrl } : {}), ...(repo.defaultBranch ? { defaultBranch: repo.defaultBranch } : {}) })
      });
    }
    discovered.value = [];
    await load();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Falha ao adicionar repositórios.";
  } finally {
    saving.value = false;
  }
}

async function remove(repo: ProjectRepo) {
  error.value = "";
  try {
    await request(`/v1/projects/${encodeURIComponent(props.projectId)}/repos/${encodeURIComponent(repo.id)}`, { method: "DELETE" });
    await load();
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Falha ao remover repositório.";
  }
}

watch(() => props.projectId, () => { discovered.value = []; void load(); }, { immediate: true });
</script>

<template>
  <section class="detail-section">
    <div class="detail-section-heading">
      <div><h3><i class="fa-solid fa-code-branch h-icon" aria-hidden="true" />Repositórios</h3><p>Repos dentro de {{ projectPath }}. Git, agentes e contexto passam a agir por repositório.</p></div>
      <button class="panel-action" type="button" :disabled="discovering" @click="discover"><i class="fa-solid fa-magnifying-glass" /> {{ discovering ? 'Procurando…' : 'Detectar repos' }}</button>
    </div>
    <div v-if="repos.length" class="file-list">
      <div v-for="repo in repos" :key="repo.id" class="file-row">
        <i class="fa-solid fa-code-branch" /><span>{{ repo.name }}<small> · {{ relativePath(repo.path) }}</small></span>
        <small v-if="statuses[repo.name]">{{ statuses[repo.name]?.branch ?? repo.defaultBranch }} · {{ statuses[repo.name]?.changed ? `${statuses[repo.name]?.changed} alteração(ões)` : 'limpo' }}</small>
        <small v-else-if="repo.defaultBranch">{{ repo.defaultBranch }}</small>
        <button class="icon-button" type="button" :disabled="!!opening" :aria-label="`Abrir shell em ${repo.name}`" title="Abrir shell neste repo" @click="openTerminal(repo, 'shell')"><i class="fa-solid fa-terminal" /></button>
        <button class="icon-button" type="button" :disabled="!!opening" :aria-label="`Abrir Claude Code em ${repo.name}`" title="Abrir Claude Code neste repo" @click="openTerminal(repo, 'claude')"><i class="fa-solid fa-code" /></button>
        <button class="icon-button" type="button" :aria-label="`Remover ${repo.name}`" @click="remove(repo)"><i class="fa-solid fa-xmark" /></button>
      </div>
    </div>
    <p v-else-if="!discovered.length" class="empty-hint">Nenhum repositório cadastrado. Sem repos, o projeto usa só a pasta raiz.</p>
    <div v-if="discovered.length" class="file-list">
      <p v-if="!candidates.length" class="empty-hint">Nenhum repositório novo encontrado.</p>
      <label v-for="repo in candidates" :key="repo.path" class="file-row">
        <input type="checkbox" :checked="selected.has(repo.path)" @change="toggle(repo.path)" />
        <span>{{ repo.name }}<small> · {{ relativePath(repo.path) }}</small></span>
        <small v-if="repo.defaultBranch">{{ repo.defaultBranch }}</small>
      </label>
      <button v-if="candidates.length" class="panel-action primary-action" type="button" :disabled="saving || !selected.size" @click="addSelected"><i class="fa-solid fa-plus" /> Adicionar {{ selected.size }} selecionado(s)</button>
    </div>
    <p v-if="error" class="form-error">{{ error }}</p>
  </section>
</template>
