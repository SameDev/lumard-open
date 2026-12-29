<script setup lang="ts">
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
const handoffAgent = ref("");
const memoryDrafts = ref<Record<number, { title: string; content: string }>>({});
const savedMemories = ref<Record<number, string>>({});
let timer: number | undefined;

const files = computed(() => (report.value ? reviewFiles(report.value) : []));
const active = computed(() => isRunActive(props.run));
const reviewed = computed(() => props.run.review ?? null);
const isolated = computed(() => props.run.isolated === true);
const base = computed(() => `/v1/agent-runs/${encodeURIComponent(props.run.fullId)}`);
const mismatch = computed(() => report.value?.notes.filter((item) => item.startsWith("ATENÇÃO") || item.includes("não bate")) ?? []);
const claims = computed(() => report.value?.agentClaims ?? null);
const handoffTargets = computed(() => Object.entries(props.availableAgents)
  .filter(([agent, available]) => available && agent !== props.run.agent)
  .map(([agent]) => ({ agent, label: ({ claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" } as Record<string, string>)[agent] ?? agent })));

function editDecisionMemory(index: number, decision: string) {
  memoryDrafts.value[index] ??= { title: `Decisão: ${props.run.task}`.slice(0, 120), content: decision };
}

async function saveDecisionMemory(index: number) {
  const draft = memoryDrafts.value[index];
  if (!draft || busy.value) return;
  const accepted = await confirmDialog({ title: "Salvar decisão na memória?", message: "O texto veio do relatório do agente e não foi verificado pelo Git. Revise título e conteúdo antes de confirmar.", confirmLabel: "Salvar memória" });
  if (!accepted) return;
  busy.value = true;
  error.value = "";
  try {
    await request("/v1/memories", { method: "POST", body: JSON.stringify({ category: "decision", title: draft.title.trim(), content: draft.content.trim() }) });
    savedMemories.value[index] = "Memória salva.";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Não foi possível salvar a decisão como memória.";
  } finally { busy.value = false; }
}

async function loadReport() {
  try {
    report.value = agentRunReportSchema.parse(await request<unknown>(`${base.value}/report`));
    error.value = "";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Não foi possível ler o relatório.";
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
    diffs.value = { ...diffs.value, [path]: { text: cause instanceof Error ? cause.message : "Sem diff disponível.", truncated: false } };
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
  if (await post("feedback", { text }, "Não foi possível enviar o ajuste.")) {
    feedback.value = "";
    note.value = "Ajuste enviado ao agente.";
  }
}

async function handoff() {
  if (!handoffAgent.value || busy.value) return;
  const raw = await post("handoff", { agent: handoffAgent.value }, "Não foi possível continuar com outra CLI.");
  if (!raw) return;
  const result = raw as { run?: { agent?: string; id?: string }; terminalId?: string; warnings?: string[] };
  note.value = `Continuação iniciada com ${result.run?.agent ?? handoffAgent.value} (sessão ${result.run?.id ?? "?"}).${result.warnings?.length ? ` ${result.warnings.join(" ")}` : ""}`;
  if (result.terminalId) emit("handedOff", result.terminalId);
  emit("changed");
}

async function answer(choice: "approve" | "allow_session" | "deny") {
  if (busy.value) return;
  const seen = props.run.promptExcerpt ?? "";
  if (!seen) { error.value = "Não consegui ler o pedido na tela; responda direto no terminal."; return; }
  const confirmText = (props.run.destructivePrompt || props.run.commitRequest) && choice !== "deny" ? approveWord.value.trim() : undefined;
  if (await post("answer", { choice, seen, ...(confirmText ? { confirmText } : {}) }, "Não foi possível responder ao agente.")) {
    approveWord.value = "";
    note.value = choice === "deny" ? "Pedido negado no terminal do agente."
      : choice === "allow_session" ? "Commit permitido nesta sessão do agente; outros comandos continuam pedindo autorização."
      : "Pedido aprovado no terminal do agente.";
    void loadReport();
    emit("changed");
  }
}

async function decide(decision: "accepted" | "discarded") {
  if (busy.value) return;
  if (decision === "discarded") {
    const confirmed = await confirmDialog({
      title: "Descartar o trabalho do agente?",
      message: isolated.value
        ? "O worktree e a branch desta sessão serão removidos. O diff completo fica salvo como patch em uma pasta de backup."
        : "Os arquivos que o agente alterou (e que estavam limpos antes) voltam ao último commit; arquivos novos são removidos. Cópias ficam em uma pasta de backup.",
      confirmLabel: "Descartar",
      danger: true
    });
    if (!confirmed) return;
  }
  const message = commitMessage.value.trim();
  const raw = await post("review", { decision, confirm: decision === "discarded", ...(decision === "accepted" && isolated.value && message ? { commitMessage: message } : {}) }, "Não foi possível concluir a revisão.");
  if (!raw) return;
  const { outcome } = agentRunReviewResponseSchema.parse(raw);
  if (outcome.decision === "accepted") {
    note.value = outcome.committed
      ? `Commit ${outcome.committed.commit} na branch ${outcome.committed.branch}. Para trazer ao seu código: ${outcome.committed.mergeCommand}`
      : outcome.branch ? `Aceito. O trabalho está na branch ${outcome.branch} (${outcome.worktreePath ?? ""}), ainda sem commit.` : "Aceito. As mudanças continuam na sua árvore de trabalho.";
  } else {
    const skipped = outcome.result?.skipped.length ?? 0;
    note.value = `Descartado${outcome.result?.backupDir ? `; backup em ${outcome.result.backupDir}` : ""}${skipped ? `; ${skipped} arquivo(s) mantidos por já estarem alterados` : ""}.`;
  }
  emit("changed");
  await loadReport();
}

const isNewFile = (path: string) => (diffs.value[path]?.text ?? "").startsWith("novo arquivo");

async function discardHunk(path: string, index: number) {
  if (busy.value) return;
  const confirmed = await confirmDialog({
    title: "Descartar este trecho?",
    message: `O trecho ${index + 1} de ${path} volta ao último commit; as outras mudanças do agente ficam. O arquivo é copiado para uma pasta de backup antes.`,
    confirmLabel: "Descartar trecho",
    danger: true
  });
  if (!confirmed) return;
  if (await post("discard-hunk", { path, index }, "Não foi possível descartar o trecho.")) {
    note.value = `Trecho ${index + 1} de ${path} descartado.`;
    const { [path]: _gone, ...rest } = diffs.value;
    diffs.value = rest;
    openPath.value = "";
    await loadReport();
  }
}

async function applyConflictResolution() {
  if (busy.value) return;
  const confirmed = await confirmDialog({
    title: "Aplicar resolução de conflitos?",
    message: "Os arquivos aceitos pelo agente serão copiados para a árvore com o merge/rebase em andamento e adicionados ao stage. Os originais ficam em backup.",
    confirmLabel: "Aplicar arquivos"
  });
  if (!confirmed) return;
  const result = await post("apply-conflicts", {}, "Não foi possível aplicar a resolução.");
  if (!result) return;
  const value = result as { applied?: string[]; backupDir?: string };
  note.value = `Resolução aplicada e staged em ${(value.applied ?? []).join(", ")}. Backup em ${value.backupDir ?? "pasta local"}. Agora revise e continue a operação Git.`;
  emit("changed");
}

async function requestMerge() {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await request<unknown>(`/v1/tools/agent.run_merge/request-confirmation`, {
      method: "POST",
      body: JSON.stringify({ description: `Mesclar a branch ${props.run.branch ?? ""} (${props.run.project}) na branch atual do repositório`, input: { id: props.run.fullId } })
    });
    note.value = "Pedido de merge enviado: ele espera a sua aprovação na lista de confirmações.";
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Não foi possível pedir o merge.";
  } finally {
    busy.value = false;
  }
}

async function release() {
  if (await post("release", {}, "Não foi possível liberar o worktree.")) {
    note.value = `Worktree removido; a branch ${props.run.branch ?? ""} continua no repositório.`;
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
  <section class="run-review" :class="{ attention: needsAnswer(run) }" aria-label="Revisão do agente">
    <header>
      <b>Revisão</b>
      <span class="state">{{ runStateText[run.state] }}</span>
      <span v-if="isolated" class="badge" :title="run.worktreePath ?? ''"><i class="icon-[lucide--git-branch]" /> {{ run.branch }}</span>
      <span v-if="run.autonomy === 'auto'" class="badge">auto</span>
      <span v-if="run.handoffFrom" class="badge">continuação</span>
      <span v-if="run.commitApprovalSession" class="badge">commits autorizados nesta sessão</span>
      <span v-if="reviewed" class="badge done">{{ reviewed.decision === 'accepted' ? 'aceito' : 'descartado' }}</span>
      <label class="split-toggle"><input v-model="splitView" type="checkbox" /> lado a lado</label>
    </header>

    <div v-if="run.limitReached && !reviewed" class="handoff">
      <p><i class="icon-[lucide--arrow-left-right]" /> Limite de uso detectado. O trabalho e o worktree foram preservados.</p>
      <div v-if="!run.handoffTo" class="actions">
        <select v-model="handoffAgent" class="select" aria-label="Continuar com outra CLI">
          <option value="">Continuar com outra CLI…</option>
          <option v-for="target in handoffTargets" :key="target.agent" :value="target.agent">{{ target.label }}</option>
        </select>
        <button class="panel-action primary-action" type="button" :disabled="busy || !handoffAgent" @click="handoff"><i class="icon-[lucide--play]" /> Continuar</button>
      </div>
      <p v-if="handoffAgent === 'agy'" class="danger-note">Antigravity ignora prompts de permissão; comandos destrutivos podem executar sem confirmação.</p>
      <p v-if="run.handoffTo" class="empty">A tarefa foi passada para outra CLI.</p>
    </div>

    <div v-if="needsAnswer(run)" class="ask">
      <p><i class="icon-[lucide--hand]" /> O agente está pedindo permissão ou uma escolha:</p>
      <pre class="prompt-excerpt" :class="{ danger: run.destructivePrompt }">{{ run.promptExcerpt }}</pre>
      <p v-if="run.commitRequest" class="danger-note"><i class="icon-[lucide--git-commit-horizontal]" /> O agente quer criar um commit. Digite <b>commitar</b> para autorizar.</p>
      <p v-else-if="run.destructivePrompt" class="danger-note"><i class="icon-[lucide--triangle-alert]" /> Parece destrutivo. Para aprovar, digite <b>aprovar</b>.</p>
      <input v-if="run.destructivePrompt || run.commitRequest" v-model="approveWord" type="text" :placeholder="run.commitRequest ? 'commitar' : 'aprovar'" :aria-label="run.commitRequest ? 'Digite commitar para autorizar' : 'Digite aprovar para confirmar'" />
      <div class="actions">
        <button class="panel-action primary-action" type="button" :disabled="busy || ((run.destructivePrompt === true || run.commitRequest === true) && approveWord.trim() !== (run.commitRequest ? 'commitar' : 'aprovar'))" title="Envia Enter (ou y) ao agente" @click="answer('approve')"><i class="icon-[lucide--check]" /> {{ run.commitRequest ? 'Permitir agora' : 'Aprovar' }}</button>
        <button v-if="run.commitRequest" class="panel-action" type="button" :disabled="busy || approveWord.trim() !== 'commitar'" title="Permite novos pedidos de git commit apenas nesta sessão" @click="answer('allow_session')"><i class="icon-[lucide--check-check]" /> Permitir nesta sessão</button>
        <button class="panel-action" type="button" :disabled="busy" title="Envia Esc (ou n) ao agente" @click="answer('deny')"><i class="icon-[lucide--x]" /> Negar</button>
      </div>
    </div>

    <div v-if="run.conflictResolution && reviewed?.decision === 'accepted' && !run.conflictsApplied" class="handoff">
      <p><i class="icon-[lucide--git-merge]" /> A resolução foi revisada no worktree isolado. Aplique os arquivos na operação original para continuar o merge/rebase.</p>
      <button class="panel-action primary-action" type="button" :disabled="busy" @click="applyConflictResolution"><i class="icon-[lucide--copy]" /> Aplicar resolução</button>
    </div>
    <p v-else-if="run.inputHint === 'stalled' || run.inputHint === 'turn_done'" class="ask muted">{{ run.stateReason }}</p>

    <ul v-if="files.length" class="files">
      <li v-for="file in files" :key="file.path">
        <button type="button" class="file-row" :class="{ open: openPath === file.path }" @click="toggleDiff(file.path)">
          <i :class="openPath === file.path ? 'icon-[lucide--chevron-down]' : 'icon-[lucide--chevron-right]'" />
          <span class="path">{{ file.path }}</span>
          <small v-if="file.preexisting" class="pre" title="Já estava alterado antes do agente">já alterado</small>
          <small v-if="file.added !== null" class="plus">+{{ file.added }}</small>
          <small v-if="file.deleted !== null" class="minus">−{{ file.deleted }}</small>
        </button>
        <DiffView v-if="openPath === file.path && diffs[file.path]" :path="file.path" :can-discard="!active && !reviewed && !file.preexisting && !isNewFile(file.path)" @discard-hunk="discardHunk(file.path, $event)" :text="diffs[file.path]!.text" :truncated="diffs[file.path]!.truncated" :split="splitView" />
        <p v-else-if="openPath === file.path" class="empty">carregando…</p>
      </li>
    </ul>
    <p v-else-if="report" class="empty">Nenhuma mudança de arquivo detectada pelo Git.</p>

    <ul v-if="mismatch.length" class="warnings"><li v-for="item in mismatch" :key="item">{{ item }}</li></ul>

    <section v-if="claims" class="claims" aria-label="O que o agente diz que fez">
      <h4>O agente relatou <small>Não verificado. A evidência é o Git acima.</small></h4>
      <ul v-if="claims.checks.length"><li v-for="check in claims.checks" :key="check.command"><code>{{ check.command }}</code> → {{ check.result }}</li></ul>
      <p v-else class="empty">Nenhuma verificação relatada.</p>
      <ul v-if="claims.failures.length" class="warnings"><li v-for="failure in claims.failures" :key="failure">{{ failure }}</li></ul>
      <ul v-if="claims.decisions.length"><li v-for="(decision, index) in claims.decisions" :key="`${index}-${decision}`">
        {{ decision }}
        <button v-if="!active && reviewed?.decision === 'accepted' && !savedMemories[index] && !memoryDrafts[index]" class="panel-action memory-propose" type="button" @click="editDecisionMemory(index, decision)">Propor como memória</button>
        <div v-if="memoryDrafts[index] && !savedMemories[index]" class="memory-draft">
          <input v-model="memoryDrafts[index]!.title" maxlength="120" aria-label="Título da memória proposta" />
          <textarea v-model="memoryDrafts[index]!.content" maxlength="10000" rows="2" aria-label="Conteúdo da memória proposta" />
          <button class="panel-action primary-action" type="button" :disabled="busy || !memoryDrafts[index]!.title.trim() || !memoryDrafts[index]!.content.trim()" @click="saveDecisionMemory(index)">Salvar memória…</button>
        </div>
        <small v-if="savedMemories[index]" class="memory-saved">{{ savedMemories[index] }}</small>
      </li></ul>
    </section>

    <section v-if="run.checks?.length" class="auto-checks" aria-label="Verificações automáticas">
      <h4>Verificações automáticas <small>rodadas quando o agente terminou</small></h4>
      <ul><li v-for="check in run.checks" :key="check.label" :class="check.timedOut || check.exitCode !== 0 ? 'fail' : 'ok'"><i :class="check.timedOut || check.exitCode !== 0 ? 'icon-[lucide--x]' : 'icon-[lucide--check]'" /> {{ check.label }}<small v-if="check.timedOut"> · tempo esgotado</small><small v-else-if="check.exitCode !== 0"> · código {{ check.exitCode ?? '?' }}</small></li></ul>
    </section>
    <AgentRunChecks v-if="!active" :run-id="run.fullId" :disabled="busy" />

    <form v-if="active" class="feedback" @submit.prevent="sendFeedback">
      <input v-model="feedback" type="text" maxlength="2000" placeholder="Pedir ajuste ao agente…" :disabled="busy" aria-label="Pedir ajuste ao agente" />
      <button class="panel-action" type="submit" :disabled="busy || !feedback.trim()">Enviar</button>
    </form>

    <div v-if="!active && !reviewed" class="decision">
      <input v-if="isolated" v-model="commitMessage" type="text" maxlength="300" placeholder="Mensagem do commit na branch (opcional)" aria-label="Mensagem do commit" />
      <div class="actions">
        <button class="panel-action primary-action" type="button" :disabled="busy" @click="decide('accepted')"><i class="icon-[lucide--check]" /> {{ isolated && commitMessage.trim() ? 'Aceitar e commitar' : 'Aceitar' }}</button>
        <button class="panel-action" type="button" :disabled="busy" @click="decide('discarded')"><i class="icon-[lucide--trash-2]" /> Descartar…</button>
      </div>
    </div>
    <div v-else-if="isolated && reviewed?.decision === 'accepted' && !active" class="actions">
      <button v-if="!run.mergedAt" class="panel-action primary-action" type="button" :disabled="busy" title="Pede a sua aprovação antes de mesclar" @click="requestMerge"><i class="icon-[lucide--git-merge]" /> Mesclar na branch atual…</button>
      <span v-else class="badge done"><i class="icon-[lucide--git-merge]" /> mesclado</span>
      <button class="panel-action" type="button" :disabled="busy" title="Remove a pasta do worktree e mantém a branch" @click="release"><i class="icon-[lucide--folder-minus]" /> Liberar worktree</button>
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
