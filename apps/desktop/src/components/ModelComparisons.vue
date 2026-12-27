<script setup lang="ts">
import type { ActivityStats } from "@lumard/contracts";

defineProps<{ rows: ActivityStats["byRequestType"] }>();
const labels: Record<string, string> = {
  image: "Com imagem", analysis: "Análise", tools: "Com ferramentas",
  short_chat: "Conversa curta", conversation: "Conversa"
};
</script>

<template>
  <section class="activity-breakdown comparison">
    <h3>Modelos por tipo de pedido (7 dias)</h3>
    <p>Compare o mesmo tipo, canal e modo solicitado. Os tempos vão do início do processamento à resposta; na voz, não medem o primeiro som. Avaliações são votos seus e podem ter viés.</p>
    <p v-if="!rows.length">Ainda não há pedidos com essas medições. Novas respostas aparecerão aqui.</p>
    <div v-else class="table-scroll">
      <table>
        <thead><tr><th>Pedido / canal</th><th>Modo solicitado → usado</th><th>Modelo</th><th>Respostas</th><th>Tempo médio</th><th>Úteis / incorretas</th><th>Sem avaliação</th></tr></thead>
        <tbody>
          <tr v-for="row in rows" :key="[row.requestType, row.channel, row.requestedMode, row.resolvedMode, row.provider, row.model].join(':')">
            <td>{{ labels[row.requestType] ?? row.requestType }} / {{ row.channel }}</td>
            <td>{{ row.requestedMode }} → {{ row.resolvedMode }}</td>
            <td>{{ row.provider }} · {{ row.model }}</td>
            <td>{{ row.replies }}</td>
            <td>{{ row.avgTurnMs === null ? '—' : `${(row.avgTurnMs / 1000).toFixed(1)} s` }} <small>({{ row.timedReplies }} medições)</small></td>
            <td>{{ row.useful }} / {{ row.incorrect }}</td>
            <td>{{ row.replies - row.useful - row.incorrect }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p>Respostas antigas sem classificação e turnos que misturaram modelos ficam fora desta comparação. Nenhuma rota é alterada por esses números.</p>
  </section>
</template>

<style scoped>
.comparison p { color: var(--text-muted); font-size: 0.85rem; margin: 0.6rem 0; }
.table-scroll { overflow-x: auto; }
table { width: 100%; border-collapse: collapse; font-size: 0.85rem; }
th, td { text-align: left; padding: 0.6rem; border-bottom: 1px solid var(--border); }
small { display: block; color: var(--text-muted); }
</style>
