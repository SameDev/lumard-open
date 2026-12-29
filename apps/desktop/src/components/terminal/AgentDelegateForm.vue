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
    <summary><i class="icon-[lucide--send]" /> Delegar uma tarefa a um agente <i class="summary-chevron icon-[lucide--chevron-right]" /></summary>
    <form @submit.prevent="submit">
      <p v-if="!project" class="hint">No scratchpad: uma pasta própria para esta tarefa, com revisão Git local.</p>
      <p v-else class="hint">Em <b>{{ project.name }}</b>{{ repoName ? ` · ${repoName}` : "" }}</p>
      <label>Agente
        <select v-model="agent" class="select"><option v-for="[kind, label] in installed" :key="kind" :value="kind">{{ label }}</option></select>
      </label>
      <label>Objetivo
        <textarea v-model="objective" rows="3" maxlength="3000" placeholder="O que o agente deve fazer" />
      </label>
      <label>Critérios de aceitação <small>um por linha (opcional)</small>
        <textarea v-model="criteria" rows="2" placeholder="Os testes passam&#10;Sem mudar a API pública" />
      </label>
      <label>Tarefa relacionada <small>opcional; injeta detalhes atuais e contexto relevante</small>
        <select v-model="selectedTask" class="select">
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
        <button class="panel-action primary-action" type="submit" :disabled="!ready"><i :class="busy ? 'icon-[lucide--loader-circle] spin' : 'icon-[lucide--play]'" /> Delegar</button>
      </div>
      <p v-if="note" class="note">{{ note }}</p>
      <p v-if="error" class="page-error">{{ error }}</p>
    </form>
  </details>
</template>

<style scoped>
.delegate { border-bottom: 1px solid var(--rule); }
summary { padding: 14px 0; font-size: 17px; font-weight: 600; letter-spacing: -.01em; cursor: pointer; }
summary:hover { text-decoration: underline; text-underline-offset: 4px; }
form { display: grid; gap: 10px; padding: 4px 0 20px; }
label { display: grid; gap: 6px; }
label small { color: var(--text-dim); font-size: 14px; }
textarea { resize: vertical; }
.check { position: relative; display: block; padding-left: 27px; }
.check input { position: absolute; top: 4px; left: 0; margin: 0; }
.hint, .note { margin: 0; color: var(--text-dim); }
.warning { margin: 0; padding: 8px 10px; border-left: 2px solid var(--warn); }
.row { display: flex; gap: 8px; }
</style>
