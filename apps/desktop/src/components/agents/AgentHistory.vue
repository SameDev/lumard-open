<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { agentHistoryDaySchema, type AgentHistoryDay } from "@lumard/contracts";
import { clockLabel } from "../../composables/useToday.js";
import { dayMarkdown, daySummary, shiftDay, turnResult } from "../../lib/agentHistory.js";
import { request } from "../../lib/api.js";
import { confirmDialog } from "../../lib/confirm.js";
import { agentNames } from "../../lib/mission.js";
import AgentMark from "./AgentMark.vue";

const pollMs = 30_000;
const day = ref<AgentHistoryDay | null>(null);
/** Empty follows today, also past midnight. */
const chosen = ref("");
const error = ref("");
const copied = ref(false);
let timer: number | undefined;

const isToday = computed(() => day.value?.date === day.value?.today);
const title = computed(() => {
  if (!day.value || isToday.value) return "Hoje";
  if (day.value.date === shiftDay(day.value.today, -1)) return "Ontem";
  return new Intl.DateTimeFormat("pt-BR", { day: "numeric", month: "long", timeZone: "UTC" }).format(new Date(`${day.value.date}T00:00:00Z`));
});

async function attempt(action: () => Promise<void>, fallback: string) {
  error.value = "";
  try { await action(); }
  catch (cause) { error.value = cause instanceof Error ? cause.message : fallback; }
}

function load() {
  return attempt(async () => {
    const asked = chosen.value;
    const read = agentHistoryDaySchema.parse(await request<unknown>(`/v1/agent-history${asked ? `?date=${asked}` : ""}`));
    if (asked === chosen.value) day.value = read;
  }, "Não foi possível ler o histórico.");
}

function move(days: number) {
  if (!day.value) return;
  const next = shiftDay(day.value.date, days);
  chosen.value = next >= day.value.today ? "" : next;
  copied.value = false;
  void load();
}

async function setEnabled(enabled: boolean) {
  if (enabled && !await confirmDialog({ title: "Guardar o histórico dos agentes?", message: "Quando um pedido termina, o Lumard guarda no banco local, por 30 dias, o começo do texto do pedido, o projeto, a duração, os commits, quantos arquivos mudaram e os testes que viu rodar. Trechos que parecem senha ou chave são removidos. Nada sai da máquina, e você pode apagar tudo quando quiser.", confirmLabel: "Guardar" })) return;
  await attempt(async () => {
    await request("/v1/agent-history", { method: "PUT", body: JSON.stringify({ enabled }) });
    await load();
  }, "Não foi possível mudar esta opção.");
}

async function clear() {
  if (!await confirmDialog({ title: "Apagar o histórico dos agentes?", message: "Apaga os pedidos guardados de todos os dias. Não dá para desfazer. Os commits e arquivos ficam como estão.", confirmLabel: "Apagar", danger: true })) return;
  await attempt(async () => {
    await request("/v1/agent-history", { method: "DELETE" });
    await load();
  }, "Não foi possível apagar o histórico.");
}

function copy() {
  return attempt(async () => {
    await navigator.clipboard.writeText(dayMarkdown(day.value?.turns ?? []));
    copied.value = true;
  }, "Não foi possível copiar.");
}

onMounted(() => {
  void load();
  timer = window.setInterval(() => { if (!document.hidden && !chosen.value) void load(); }, pollMs);
});
onUnmounted(() => window.clearInterval(timer));
</script>

<template>
  <section v-if="day || error" class="log-section history">
    <header>
      <h2>{{ title }}</h2>
      <nav v-if="day?.enabled || day?.turns.length" aria-label="Dia do histórico">
        <button type="button" class="action-link" @click="move(-1)">Dia anterior</button>
        <button v-if="!isToday" type="button" class="action-link" @click="move(1)">Dia seguinte</button>
      </nav>
    </header>
    <p v-if="error" class="log-error" role="alert">{{ error }}</p>
    <template v-if="day">
      <template v-if="!day.enabled">
        <p class="quiet">Guarde o que cada agente fez, para lembrar no fim do dia ou contar na daily.</p>
        <button type="button" class="action-primary" @click="setEnabled(true)">Guardar histórico</button>
      </template>
      <p v-if="day.enabled || day.turns.length" class="quiet" aria-live="polite">{{ daySummary(day.turns) }}</p>
      <ol v-if="day.turns.length">
        <li v-for="turn in day.turns" :key="`${turn.startedAt}-${turn.agent}-${turn.project}`">
          <time>{{ clockLabel(turn.startedAt) }}</time>
          <AgentMark :agent="turn.agent" group="open" class="mark" />
          <div>
            <p :title="turn.task ?? ''"><strong>{{ turn.project }}</strong> {{ turn.task ?? "pedido sem texto" }}</p>
            <small>{{ agentNames[turn.agent] ?? turn.agent }} · {{ turnResult(turn) }}</small>
          </div>
        </li>
      </ol>
      <footer v-if="day.enabled || day.turns.length">
        <button v-if="day.turns.length" type="button" class="action-link" @click="copy">{{ copied ? "Copiado" : "Copiar resumo" }}</button>
        <button v-if="day.enabled" type="button" class="action-link" @click="setEnabled(false)">Parar de guardar</button>
        <button type="button" class="action-link" @click="clear">Apagar tudo</button>
      </footer>
    </template>
  </section>
</template>

<style scoped>
ol { margin: 14px 0 0; padding: 0; list-style: none; }
li { display: grid; grid-template-columns: 44px 18px minmax(0, 1fr); column-gap: 14px; align-items: start; padding: 11px 0; border-top: 1px solid var(--rule); }
time { padding-top: 2px; color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; font-variant-numeric: tabular-nums; }
.mark { --size: 18px; margin-top: 1px; }
.mark :deep(i) { display: none; }
.mark :deep(svg) { opacity: 1; }
p { margin: 0; font-size: 14px; line-height: 1.45; overflow-wrap: anywhere; }
li p { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
strong { margin-right: 6px; font-weight: 500; }
small { display: block; margin-top: 3px; color: var(--text-dim); font-size: 14px; line-height: 1.45; overflow-wrap: anywhere; }
.quiet { color: var(--text-dim); font-size: 14px; }
.quiet + .action-primary { margin-top: 12px; }
nav, footer { display: flex; flex-wrap: wrap; gap: 8px 16px; }
footer { margin-top: 12px; }
</style>
