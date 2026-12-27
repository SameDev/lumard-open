<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { Project, ProjectRepo } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { buildDelegation } from "../../lib/agentReview.js";

const props = defineProps<{ projects: Project[]; projectId: string; repos: ProjectRepo[]; repoId: string; agents: Record<string, boolean> }>();
const emit = defineEmits<{ started: [] }>();

const names: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" };
const agent = ref("claude");
const objective = ref("");
const criteria = ref("");
const isolated = ref(true);
const linkDependencies = ref(true);
const autonomy = ref(false);
const autoChecks = ref(false);
const busy = ref(false);
const error = ref("");
const note = ref("");
const taskOptions = ref<Array<{ source: "clickup"; id: string; title: string; status?: string | null; code?: string | null }>>([]);
const selectedTask = ref("");
const taskOptionsLoaded = ref(false);

const project = computed(() => props.projects.find((item) => item.id === props.projectId));
const installed = computed(() => Object.entries(names).filter(([kind]) => props.agents[kind]));
const repoName = computed(() => props.repos.find((item) => item.id === props.repoId)?.name);
const ready = computed(() => objective.value.trim().length > 0 && !busy.value);
const taskRef = computed(() => {
  const task = taskOptions.value.find((item) => `${item.source}:${item.id}` === selectedTask.value);
  return task ? { source: task.source, id: task.id } : undefined;
});

watch(agent, (value) => { if (value !== "claude" && value !== "codex" && value !== "agy") autonomy.value = false; });

async function loadTaskOptions() {
  taskOptionsLoaded.value = true;
  try {
    const result = await request<{ tasks: typeof taskOptions.value }>("/v1/agent-runs/context-options");
    taskOptions.value = result.tasks;
  } catch { taskOptions.value = []; }
}
watch(() => props.projectId, () => { if (taskOptionsLoaded.value) void loadTaskOptions(); });
function onDelegateToggle(event: Event) {
  if ((event.currentTarget as HTMLDetailsElement).open && !taskOptionsLoaded.value) void loadTaskOptions();
}

async function submit() {
  if (!ready.value) return;
  busy.value = true;
  error.value = "";
  note.value = "";
  try {
    const started = await request<{ runId?: string; warnings?: string[] }>("/v1/agent-runs", {
      method: "POST",
      body: JSON.stringify(buildDelegation({ project: project.value?.slug ?? "", agent: agent.value, objective: objective.value, criteria: criteria.value, repo: repoName.value, isolated: Boolean(project.value) && isolated.value, linkDependencies: linkDependencies.value, autonomy: autonomy.value, autoChecks: autoChecks.value, ...(taskRef.value ? { taskRef: taskRef.value } : {}) }))
    });
    note.value = `Sessão ${started.runId ?? ""} iniciada.${started.warnings?.length ? ` ${started.warnings.join(" ")}` : ""}`;
    objective.value = "";
    criteria.value = "";
    emit("started");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Não foi possível iniciar a delegação.";
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <details class="delegate" @toggle="onDelegateToggle">
    <summary><i class="fa-solid fa-paper-plane" /> Delegar uma tarefa a um agente</summary>
    <form @submit.prevent="submit">
      <p v-if="!project" class="hint">No scratchpad: uma pasta própria para esta tarefa, com revisão Git local.</p>
      <p v-else class="hint">Em <b>{{ project.name }}</b>{{ repoName ? ` · ${repoName}` : "" }}</p>
      <label>Agente
        <select v-model="agent" class="select select-bordered select-sm"><option v-for="[kind, label] in installed" :key="kind" :value="kind">{{ label }}</option></select>
      </label>
      <label>Objetivo
        <textarea v-model="objective" rows="3" maxlength="3000" placeholder="O que o agente deve fazer" />
      </label>
      <label>Critérios de aceitação <small>um por linha (opcional)</small>
        <textarea v-model="criteria" rows="2" placeholder="Os testes passam&#10;Sem mudar a API pública" />
      </label>
      <label>Tarefa relacionada <small>opcional; injeta detalhes atuais e contexto relevante</small>
        <select v-model="selectedTask" class="select select-bordered select-sm">
          <option value="">Sem tarefa</option>
          <option v-for="task in taskOptions" :key="`${task.source}:${task.id}`" :value="`${task.source}:${task.id}`">ClickUp · {{ task.code ? `${task.code} · ` : "" }}{{ task.title }}{{ task.status ? ` · ${task.status}` : "" }}</option>
        </select>
      </label>
      <label v-if="project" class="check"><input v-model="isolated" type="checkbox" /> Worktree próprio (não mexe na sua árvore e permite vários ao mesmo tempo)</label>
      <label v-if="project && isolated" class="check"><input v-model="linkDependencies" type="checkbox" /> Ligar o node_modules do repositório quando existir <small>(alterações feitas nele também afetam o repo)</small></label>
      <label v-if="agent === 'claude' || agent === 'codex' || agent === 'agy'" class="check"><input v-model="autonomy" type="checkbox" /> Modo auto <small v-if="agent !== 'agy'">executa edições e comandos comuns sem pedir aprovação. Ações destrutivas e commit/push/merge/deploy continuam aguardando você.</small><small v-else>inicia o Antigravity sem prompts de permissão, como no modo normal dele.</small></label>
      <p v-if="agent === 'agy'" class="warning">O Antigravity usa <code>--dangerously-skip-permissions</code>: comandos destrutivos podem executar sem confirmação, inclusive antes da revisão. Confira o diff e os commits antes de aceitar o resultado.</p>
      <p v-if="autonomy && !isolated" class="warning">O agente trabalhará diretamente na árvore do repositório. O Lumard vai registrar a contagem de arquivos que já estavam alterados e separá-los no review.</p>
      <label class="check"><input v-model="autoChecks" type="checkbox" /> Rodar as verificações do projeto (lint, testes, build) quando o agente terminar bem</label>
      <div class="row">
        <button class="panel-action primary-action" type="submit" :disabled="!ready"><i class="fa-solid" :class="busy ? 'fa-spinner fa-spin' : 'fa-play'" /> Delegar</button>
      </div>
      <p v-if="note" class="note">{{ note }}</p>
      <p v-if="error" class="page-error">{{ error }}</p>
    </form>
  </details>
</template>

<style scoped>
.delegate { margin: 0 0 14px; border: 1px solid var(--hairline); border-radius: var(--r-sm); background: var(--surface-1); }
summary { padding: 10px 14px; color: var(--text-dim); cursor: pointer; font-family: var(--font-mono); font-size: 11px; letter-spacing: .06em; }
summary:hover { color: var(--accent-soft); }
form { display: grid; gap: 10px; padding: 4px 14px 14px; font-size: 12px; }
label { display: grid; gap: 5px; color: var(--text-dim); font-family: var(--font-mono); font-size: 10px; letter-spacing: .06em; text-transform: uppercase; }
label small { letter-spacing: 0; text-transform: none; color: var(--text-faint); }
textarea { padding: 8px 10px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text); background: var(--surface-2); font: inherit; font-family: var(--font-sans, inherit); font-size: 12px; letter-spacing: 0; text-transform: none; resize: vertical; }
.check { display: flex; align-items: center; gap: 8px; letter-spacing: 0; text-transform: none; font-family: inherit; font-size: 12px; }
.hint, .note { margin: 0; color: var(--text-dim); }
.warning { margin: 0; padding: 8px 10px; border-left: 2px solid var(--warning, #d89d35); color: var(--text-dim); background: var(--surface-2); }
.row { display: flex; gap: 8px; }
</style>
