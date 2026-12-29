<script setup lang="ts">
import { t, type MessageKey } from "../i18n/index.js";
import type { ActivityStats } from "@lumard/contracts";

defineProps<{ rows: ActivityStats["byRequestType"] }>();
const labels: Partial<Record<string, MessageKey>> = {
  image: "comparisons.image", analysis: "comparisons.analysis", tools: "comparisons.tools",
  short_chat: "comparisons.shortChat", conversation: "comparisons.conversation"
};

function requestLabel(type: string): string {
  const key = labels[type];
  return key ? t(key) : type;
}
</script>

<template>
  <section class="activity-breakdown comparison">
    <h3>{{ t("comparisons.title") }}</h3>
    <p>{{ t("comparisons.intro") }}</p>
    <p v-if="!rows.length">{{ t("comparisons.empty") }}</p>
    <div v-else class="table-scroll">
      <table>
        <thead><tr><th>{{ t("comparisons.requestColumn") }}</th><th>{{ t("comparisons.modeColumn") }}</th><th>{{ t("common.model") }}</th><th>{{ t("comparisons.repliesColumn") }}</th><th>{{ t("comparisons.timeColumn") }}</th><th>{{ t("comparisons.ratingColumn") }}</th><th>{{ t("comparisons.unratedColumn") }}</th></tr></thead>
        <tbody>
          <tr v-for="row in rows" :key="[row.requestType, row.channel, row.requestedMode, row.resolvedMode, row.provider, row.model].join(':')">
            <td>{{ requestLabel(row.requestType) }} / {{ row.channel }}</td>
            <td>{{ row.requestedMode }} → {{ row.resolvedMode }}</td>
            <td>{{ row.provider }} · {{ row.model }}</td>
            <td>{{ row.replies }}</td>
            <td>{{ row.avgTurnMs === null ? '—' : `${(row.avgTurnMs / 1000).toFixed(1)} s` }} <small>{{ t("comparisons.measurements", { count: row.timedReplies }) }}</small></td>
            <td>{{ row.useful }} / {{ row.incorrect }}</td>
            <td>{{ row.replies - row.useful - row.incorrect }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p>{{ t("comparisons.footnote") }}</p>
  </section>
</template>

<style scoped>
.comparison p { color: var(--text-dim); font-size: 0.85rem; margin: 0.6rem 0; }
.table-scroll { overflow-x: auto; }
table { width: 100%; border-collapse: collapse; font-size: 0.85rem; }
th, td { text-align: left; padding: 0.6rem; border-bottom: 1px solid var(--border); }
small { display: block; color: var(--text-dim); }
</style>
