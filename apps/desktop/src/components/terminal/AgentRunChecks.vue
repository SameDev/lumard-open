<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { agentRunCheckResultSchema, agentRunChecksSchema, type AgentRunCheckResult } from "@lumard/contracts";
import { request } from "../../lib/api.js";

const props = defineProps<{ runId: string; disabled: boolean }>();

const checks = ref<Array<{ id: string; label: string }>>([]);
const results = ref<Record<string, AgentRunCheckResult>>({});
const running = ref("");
const error = ref("");

const base = () => `/v1/agent-runs/${encodeURIComponent(props.runId)}/checks`;

async function load() {
  try {
    checks.value = agentRunChecksSchema.parse(await request<unknown>(base())).checks;
  } catch {
    checks.value = [];
  }
}

async function run(id: string) {
  if (running.value) return;
  running.value = id;
  error.value = "";
  try {
    const result = agentRunCheckResultSchema.parse(await request<unknown>(base(), { method: "POST", body: JSON.stringify({ id }) }));
    results.value = { ...results.value, [id]: result };
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "Não foi possível rodar a verificação.";
  } finally {
    running.value = "";
  }
}

const tone = (result: AgentRunCheckResult | undefined) => (!result ? "" : result.exitCode === 0 ? "ok" : "fail");
const outcome = (result: AgentRunCheckResult) => (result.timedOut ? "tempo esgotado" : result.exitCode === 0 ? "passou" : `falhou (${result.exitCode ?? "?"})`);

watch(() => props.runId, () => { results.value = {}; void load(); });
onMounted(load);
</script>

<template>
  <section v-if="checks.length" class="checks" aria-label="Verificações do projeto">
    <h4>Verificações <small>rodadas por você, no worktree do run</small></h4>
    <ul>
      <li v-for="check in checks" :key="check.id">
        <button type="button" class="panel-action" :disabled="disabled || Boolean(running)" @click="run(check.id)">
          <i class="fa-solid" :class="running === check.id ? 'fa-spinner fa-spin' : 'fa-play'" /> {{ check.label }}
        </button>
        <span v-if="results[check.id]" class="result" :class="tone(results[check.id])">{{ outcome(results[check.id]!) }} · {{ Math.round(results[check.id]!.durationMs / 1000) }} s</span>
        <pre v-if="results[check.id] && results[check.id]!.exitCode !== 0" class="out">{{ results[check.id]!.output }}</pre>
      </li>
    </ul>
    <p v-if="error" class="page-error">{{ error }}</p>
  </section>
</template>

<style scoped>
.checks { display: grid; gap: 6px; }
h4 { margin: 0; color: var(--text); font-family: var(--font-mono); font-size: 10px; font-weight: 500; letter-spacing: .08em; text-transform: uppercase; }
h4 small { color: var(--text-faint); letter-spacing: 0; text-transform: none; }
ul { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
li { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.panel-action { font-family: var(--font-mono); font-size: 11px; }
.result { font-family: var(--font-mono); font-size: 11px; }
.result.ok { color: var(--ok); }
.result.fail { color: var(--danger); }
.out { width: 100%; max-height: 200px; margin: 0; padding: 8px 10px; overflow: auto; border: 1px solid var(--hairline); border-radius: var(--r-xs); background: var(--bg); color: var(--text-dim); font-family: var(--font-mono); font-size: 11px; white-space: pre-wrap; }
</style>
