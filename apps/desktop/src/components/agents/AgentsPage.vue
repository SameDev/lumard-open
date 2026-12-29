<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { agentAnswersSchema, agentHooksResponseSchema, agentHooksSchema, type AgentHooks, type AgentRun } from "@lumard/contracts";
import { useMission } from "../../composables/useMission.js";
import { usePullRequests } from "../../composables/usePullRequests.js";
import { formatElapsed, needsAnswer } from "../../lib/agentReview.js";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { agentNames, type MissionGroup, type MissionItem } from "../../lib/mission.js";
import AgentTimeline from "../today/AgentTimeline.vue";
import AgentHistory from "./AgentHistory.vue";
import AgentMark from "./AgentMark.vue";
import PermissionAnswer from "./PermissionAnswer.vue";
import PullRequestList from "./PullRequestList.vue";
import TurnReport from "./TurnReport.vue";
import UsageMeter from "./UsageMeter.vue";

const props = defineProps<{ localControl: boolean }>();
const emit = defineEmits<{ open: [terminalId: string] }>();

const { mission, summary, usage, now, loaded, error, refresh } = useMission(() => props.localControl);

const sections: Array<{ group: MissionGroup; title: string }> = [
  { group: "needsYou", title: "Precisam de você" },
  { group: "working", title: "Rodando" },
  { group: "done", title: "Prontos" },
  { group: "open", title: "Abertos" }
];
const visible = computed(() => sections.filter((section) => mission.value[section.group].length > 0));

const busy = ref("");
const reviewing = ref("");
const reviewable = (item: MissionItem) => item.source.kind === "session" && item.group === "done";
const actionError = ref("");

const sincePrefix: Record<MissionGroup, string> = { needsYou: "esperando há", working: "há", done: "terminou há", open: "aberto há" };
const elapsed = (item: MissionItem) => (item.since ? `${sincePrefix[item.group]} ${formatElapsed(now.value - Date.parse(item.since))}` : "");
const askingRun = (item: MissionItem): AgentRun | null => (item.source.kind === "run" && needsAnswer(item.source.run) ? item.source.run : null);
const terminalOf = (item: MissionItem) => (item.source.kind === "run" ? item.source.run.terminalId : item.source.kind === "terminal" ? item.source.terminal.id : "");
/** Commits and destructive requests need a typed word, which only the review has. */
const quickAnswer = (run: AgentRun) => Boolean(run.promptExcerpt) && !run.destructivePrompt && !run.commitRequest;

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
  return act(item, () => request(`/v1/agent-runs/${encodeURIComponent(run.fullId)}/answer`, { method: "POST", body: JSON.stringify({ choice, seen: run.promptExcerpt }) }), "Não foi possível responder ao agente.");
}

function focusWindow(item: MissionItem, pid: number) {
  return act(item, () => request(`/v1/agent-sessions/${pid}/focus`, { method: "POST" }), "Não foi possível trazer a janela.");
}

async function stop(item: MissionItem) {
  const confirmed = await confirmDialog({ title: "Parar este agente?", message: `${agentNames[item.agent] ?? item.agent} em ${item.project} será encerrado. Os arquivos que ele já mudou ficam como estão.`, confirmLabel: "Parar", danger: true });
  if (confirmed) await act(item, () => request(`/v1/terminals/${encodeURIComponent(terminalOf(item))}`, { method: "DELETE" }), "Não foi possível parar o agente.");
}

const hooks = ref<AgentHooks[]>([]);
const hooksBusy = ref(false);
const hooksNote = ref("");
const hooksError = ref("");
const pendingHooks = computed(() => hooks.value.filter((item) => item.status === "missing" || item.status === "outdated"));
const claudeHooks = computed(() => hooks.value.find((item) => item.agent === "claude"));
const claudePending = computed(() => pendingHooks.value.find((item) => item.agent === "claude"));
const codexInstalled = computed(() => hooks.value.some((item) => item.agent === "codex" && item.status === "installed"));

const hooksText: Record<AgentHooks["status"], string> = {
  installed: "Acompanhando",
  outdated: "Precisa atualizar",
  missing: "Só se está aberto",
  unreadable: "Configuração ilegível",
  absent: "Não instalado"
};

async function loadHooks() {
  try {
    hooks.value = agentHooksResponseSchema.parse(await request<unknown>("/v1/agent-hooks")).agents;
  } catch (cause) {
    hooksError.value = cause instanceof Error ? cause.message : "Não foi possível ler a configuração dos agentes.";
  }
}

async function changeHooks(targets: AgentHooks[], install: boolean) {
  if (hooksBusy.value || !targets.length) return;
  const names = targets.map((item) => agentNames[item.agent] ?? item.agent).join(", ");
  const paths = targets.map((item) => item.path).join(", ");
  const confirmed = await confirmDialog(install
    ? { title: `Acompanhar ${names}?`, message: `O Lumard adiciona hooks em ${paths}, sem mexer nos seus, e guarda antes uma cópia do que já existir. Eles anotam só nesta máquina, em memória (em disco só se você ligar o histórico), quando cada sessão começa, trabalha, pergunta e termina, com o texto do seu último pedido, a mensagem final do agente, os caminhos dos arquivos que ele edita e, no Claude Code, os comandos que ele roda.${targets.some((item) => item.agent === "claude") ? " No Claude Code, a sua status line passa por um comando do Lumard que lê os limites de 5h e 7d; o que ela mostra não muda. Os pedidos de permissão só passam pelo Lumard se você ligar Responder daqui." : ""} Os hooks não enviam nada para a rede. Se o Telegram estiver conectado, o Lumard avisa por lá quando um agente espera demais ou quando dois mexem no mesmo arquivo, só com o projeto, os agentes e o tempo.`, confirmLabel: "Acompanhar" }
    : { title: `Parar de acompanhar ${names}?`, message: `Só os hooks do Lumard saem de ${paths}. As sessões continuam aparecendo, sem detalhe do que estão fazendo.`, confirmLabel: "Remover", danger: true });
  if (!confirmed) return;
  hooksBusy.value = true;
  hooksError.value = "";
  hooksNote.value = "";
  try {
    for (const target of targets) {
      const changed = agentHooksSchema.parse(await request<unknown>(`/v1/agent-hooks/${target.agent}`, { method: install ? "POST" : "DELETE" }));
      hooks.value = hooks.value.map((item) => (item.agent === changed.agent ? changed : item));
    }
    hooksNote.value = install ? "Pronto. Codex, OpenCode e Antigravity já abertos precisam ser reabertos." : "Removido.";
  } catch (cause) {
    hooksError.value = cause instanceof Error ? cause.message : "Não foi possível alterar a configuração do agente.";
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
  if (enabled && !await confirmDialog({ title: "Responder ao Claude Code pelo Lumard?", message: "Quando o Claude Code pedir permissão, o comando inteiro aparece aqui e na pílula com Permitir e Negar. Cada resposta vale só para aquele pedido, e o Lumard nunca responde sozinho. O terminal continua funcionando: vale quem responder primeiro.", confirmLabel: "Ligar" })) return;
  answersError.value = "";
  try {
    answersEnabled.value = agentAnswersSchema.parse(await request<unknown>("/v1/agent-answers", { method: "PUT", body: JSON.stringify({ enabled }) })).enabled;
  } catch (cause) {
    answersError.value = cause instanceof Error ? cause.message : "Não foi possível mudar esta opção.";
  }
}

const { status: pulls, error: pullsError, setEnabled: setPulls } = usePullRequests();
const pullsText = computed(() => {
  if (!pulls.value?.enabled) return "Acompanhe o CI, a revisão e os conflitos dos seus PRs abertos no GitHub.";
  if (!pulls.value.checkedAt) return "Lendo o GitHub…";
  if (pulls.value.failed) return "Não consegui ler o GitHub. Entre com gh auth login no terminal ou configure o GITHUB_TOKEN.";
  return pulls.value.pulls.length ? "O Lumard avisa quando o CI de um deles termina." : "Nenhum PR seu aberto.";
});

async function togglePulls() {
  const enabled = !pulls.value?.enabled;
  if (enabled && !await confirmDialog({ title: "Acompanhar seus PRs no GitHub?", message: "O Lumard lê os seus PRs abertos, em todos os repositórios, a cada minuto, com o GITHUB_TOKEN ou com o seu login do gh. Ele só lê, nunca comenta, aprova nem faz merge. Quando um CI termina, ele avisa, também no Telegram se estiver conectado, só com o repositório e o número do PR.", confirmLabel: "Ligar" })) return;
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

    <AgentTimeline class="agents-band" :local-control="localControl" />
    <div class="log-body">
      <div>
        <p class="visually-hidden" aria-live="polite">{{ error ? "Sem leitura da máquina" : loaded ? summary : "Lendo a máquina" }}</p>
        <p v-if="error || actionError" class="log-error" role="alert">{{ actionError || error }}</p>

        <section v-for="section in visible" :key="section.group" class="log-section" :class="`group-${section.group}`">
          <header><h2>{{ section.title }}</h2></header>
          <ul>
            <li v-for="item in mission[section.group]" :key="item.key" :aria-busy="busy === item.key">
              <AgentMark class="mark" :agent="item.agent" :group="item.group" />
              <div class="body">
                <h3>{{ item.project }}</h3>
                <p class="text" :title="item.text">{{ item.text }}</p>
                <p class="detail">{{ agentNames[item.agent] ?? item.agent }}<template v-if="item.detail"> · {{ item.detail }}</template></p>
                <p v-if="item.clash" class="clash" role="status">{{ item.clash }}. Um pode apagar o trabalho do outro.</p>
                <PermissionAnswer v-if="item.source.kind === 'session' && item.source.session.permission" class="permission" :pid="item.source.session.pid" :permission="item.source.session.permission" :disabled="!localControl" @answered="refresh" />
                <pre v-if="askingRun(item)?.promptExcerpt">{{ askingRun(item)?.promptExcerpt }}</pre>
              </div>
              <div class="side">
                <time>{{ elapsed(item) }}</time>
                <div class="actions">
                  <button v-if="reviewable(item)" type="button" class="action-link" :disabled="!localControl" :aria-expanded="reviewing === item.key" @click="reviewing = reviewing === item.key ? '' : item.key">{{ reviewing === item.key ? "Fechar" : "O que mudou" }}</button>
                  <template v-if="askingRun(item) && quickAnswer(askingRun(item)!)">
                    <button type="button" class="action-primary" :disabled="!localControl || Boolean(busy)" @click="answer(item, askingRun(item)!, 'approve')">Aprovar</button>
                    <button type="button" class="action-secondary" :disabled="!localControl || Boolean(busy)" @click="answer(item, askingRun(item)!, 'deny')">Recusar</button>
                  </template>
                  <button v-if="item.source.kind === 'session'" type="button" class="action-link" :disabled="!localControl || Boolean(busy)" @click="focusWindow(item, item.source.session.pid)">Ir para a janela</button>
                  <template v-else>
                    <button type="button" class="action-link" :disabled="!localControl" @click="emit('open', terminalOf(item))">{{ item.group === "done" ? "Revisar" : "Abrir" }}</button>
                    <button v-if="item.group === 'working' || item.source.kind === 'terminal'" type="button" class="action-link" :disabled="!localControl || Boolean(busy)" @click="stop(item)">Parar</button>
                  </template>
                </div>
              </div>
              <TurnReport v-if="reviewing === item.key && reviewable(item) && item.source.kind === 'session'" :key="item.since ?? item.key" class="turn" :pid="item.source.session.pid" />
            </li>
          </ul>
        </section>

        <PullRequestList v-if="pulls?.pulls.length" :pulls="pulls.pulls" :local-control="localControl" />
        <AgentHistory />
      </div>

      <aside class="log-margin">
        <section v-if="usage.length || claudePending || claudeHooks?.status === 'installed'" class="margin-block">
          <h2>Limites dos planos</h2>
          <UsageMeter v-for="item in usage" :key="item.agent" :usage="item" :now="now" />
          <template v-if="claudePending">
            <p>Para ver os limites de 5h e 7d do Claude Code, o Lumard precisa {{ claudePending.status === "outdated" ? "atualizar os hooks dele" : "acompanhar ele" }}.</p>
            <button type="button" class="action-primary" :disabled="!localControl || hooksBusy" @click="changeHooks([claudePending], true)">{{ claudePending.status === "outdated" ? "Atualizar" : "Acompanhar" }}</button>
          </template>
          <p v-else-if="!usage.length">Aparecem depois da próxima resposta do Claude Code (planos por assinatura) ou do Codex.</p>
        </section>

        <section v-if="pillVisible !== null" class="margin-block">
          <h2>Pílula na tela</h2>
          <p>Fica no topo, por cima das janelas, e avisa quando um agente precisa de você.</p>
          <button type="button" :class="pillVisible ? 'action-secondary' : 'action-primary'" @click="togglePill">{{ pillVisible ? "Esconder" : "Mostrar" }}</button>
        </section>

        <section v-if="answersEnabled !== null" class="margin-block">
          <h2>Responder daqui</h2>
          <p v-if="answersEnabled && claudeHooks?.status !== 'installed'">Ligado, mas faltam os hooks atuais do Claude Code. Atualize na lista abaixo.</p>
          <p v-else>{{ answersEnabled ? "Os pedidos de permissão do Claude Code aparecem aqui e na pílula." : "Permita ou negue os pedidos do Claude Code sem ir até o terminal." }}</p>
          <button type="button" :class="answersEnabled ? 'action-secondary' : 'action-primary'" :disabled="!localControl && !answersEnabled" @click="toggleAnswers">{{ answersEnabled ? "Desligar" : "Ligar" }}</button>
          <p v-if="answersError" class="log-error" role="alert">{{ answersError }}</p>
        </section>

        <section v-if="pulls" class="margin-block">
          <h2>PRs do GitHub</h2>
          <p>{{ pullsText }}</p>
          <button type="button" :class="pulls.enabled ? 'action-secondary' : 'action-primary'" @click="togglePulls">{{ pulls.enabled ? "Desligar" : "Ligar" }}</button>
          <p v-if="pullsError" class="log-error" role="alert">{{ pullsError }}</p>
        </section>

        <section class="margin-block">
          <h2>O que o Lumard acompanha</h2>
          <ul class="hooked">
            <li v-for="item in hooks" :key="item.agent">
              <AgentMark :agent="item.agent" :group="item.status === 'installed' ? 'working' : 'open'" class="small" />
              <div><strong>{{ agentNames[item.agent] }}</strong><small>{{ hooksText[item.status] }}</small></div>
              <button v-if="item.status === 'installed'" type="button" class="action-link" :disabled="!localControl || hooksBusy" @click="changeHooks([item], false)">Remover</button>
              <button v-else-if="item.status === 'missing' || item.status === 'outdated'" type="button" class="action-link" :disabled="!localControl || hooksBusy" @click="changeHooks([item], true)">{{ item.status === "outdated" ? "Atualizar" : "Acompanhar" }}</button>
            </li>
          </ul>
          <button v-if="pendingHooks.length > 1" type="button" class="action-primary" :disabled="!localControl || hooksBusy" @click="changeHooks(pendingHooks, true)">Acompanhar todos</button>
          <p v-if="codexInstalled" class="hint">O Codex só roda hooks que você aprovou: digite <code>/hooks</code> nele e confie nos do Lumard.</p>
          <p v-if="hooksNote" role="status">{{ hooksNote }}</p>
          <p v-if="hooksError" class="log-error" role="alert">{{ hooksError }}</p>
        </section>

        <p v-if="!localControl" class="off">Para agir sobre os agentes daqui, ligue o Controle local em Preferências.</p>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.log-body > div > .log-section:first-of-type { margin-top: 0; }
ul { margin: 0; padding: 0; list-style: none; }
li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; column-gap: 16px; padding: 18px 0; border-top: 1px solid var(--rule); }
.mark { --size: 28px; margin-top: 1px; }
h3 { margin: 0; overflow-wrap: anywhere; font-size: 18px; font-weight: 500; line-height: 1.35; }
.text { display: -webkit-box; margin: 4px 0 0; overflow: hidden; overflow-wrap: anywhere; font-size: 15px; line-height: 1.45; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
.group-needsYou h3 { color: var(--turn-text); }
.log-body { padding: 34px var(--page-x) 48px; }
.detail { margin: 5px 0 0; overflow-wrap: anywhere; color: var(--text-dim); font-size: 14px; line-height: 1.45; }
pre { max-height: 180px; margin: 10px 0 0; padding: 0 0 0 12px; overflow: auto; border-left: 1px solid var(--hairline-strong); color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; }
.clash { margin: 8px 0 0; overflow-wrap: anywhere; color: var(--danger); font-size: 14px; line-height: 1.45; }
.permission { margin-top: 12px; }
.turn { grid-column: 2 / -1; }
.side { display: grid; align-content: start; justify-items: end; gap: 10px; padding-top: 5px; }
time { color: var(--text-faint); font-family: var(--font-mono); font-size: 14px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px 12px; }
.margin-block p, .off { margin: 0 0 12px; color: var(--text-dim); font-size: 14px; line-height: 1.5; }
.margin-block .log-error { margin: 12px 0 0; color: var(--danger); }
.margin-block [role="status"] { margin: 12px 0 0; }
.hooked { margin-bottom: 16px; }
.hooked li { grid-template-columns: 16px minmax(0, 1fr) auto; column-gap: 12px; align-items: center; padding: 9px 0; }
li:first-child { border-top: 0; }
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
