<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, ref } from "vue";
import type { PullRequest } from "@lumard/contracts";
import { request } from "../../lib/api.js";
import { pullState, pullTone, sortPulls } from "../../lib/pulls.js";

const props = defineProps<{ pulls: PullRequest[]; localControl: boolean }>();

const firstRows = 5;
const all = ref(false);
const error = ref("");
const sorted = computed(() => sortPulls(props.pulls));
const rows = computed(() => (all.value ? sorted.value : sorted.value.slice(0, firstRows)));
const shortName = (pull: PullRequest) => pull.repository.split("/").at(-1) ?? pull.repository;

async function open(pull: PullRequest) {
  error.value = "";
  try {
    await request("/v1/pull-requests/open", { method: "POST", body: JSON.stringify({ repository: pull.repository, number: pull.number }) });
  } catch (cause) { error.value = cause instanceof Error ? cause.message : t("pulls.openFailed"); }
}
</script>

<template>
  <section class="log-section pulls">
    <header><h2>{{ t("pulls.yours") }}</h2></header>
    <p v-if="error" class="log-error" role="alert">{{ error }}</p>
    <ul>
      <li v-for="pull in rows" :key="pull.url">
        <i :class="pullTone(pull)" aria-hidden="true"></i>
        <div>
          <h3>{{ shortName(pull) }} <span>#{{ pull.number }}</span></h3>
          <p class="title" :title="pull.title">{{ pull.title }}</p>
          <p class="state" :class="pullTone(pull)">{{ pullState(pull) }}</p>
        </div>
        <button type="button" class="action-link" :disabled="!localControl" :aria-label="t('pulls.openLabel', { number: pull.number, repository: shortName(pull) })" @click="open(pull)">{{ t("common.open") }}</button>
      </li>
    </ul>
    <button v-if="sorted.length > firstRows" type="button" class="action-link more" :aria-expanded="all" @click="all = !all">{{ all ? t("common.showLess") : t("pulls.showAll", { count: sorted.length }) }}</button>
  </section>
</template>

<style scoped>
ul { margin: 0; padding: 0; list-style: none; }
li { display: grid; grid-template-columns: 28px minmax(0, 1fr) auto; column-gap: 16px; align-items: start; padding: 16px 0; border-top: 1px solid var(--rule); }
li:first-child { border-top: 0; }
i { justify-self: center; width: 9px; height: 9px; margin-top: 8px; border-radius: 50%; background: var(--text-faint); }
i.bad { background: var(--danger); }
i.running { background: var(--accent); }
i.good { background: var(--ok); }
h3 { margin: 0; overflow-wrap: anywhere; font-size: 16px; font-weight: 500; line-height: 1.4; }
h3 span { color: var(--text-dim); font-family: var(--font-mono); font-size: 14px; font-weight: 400; }
p { margin: 3px 0 0; overflow-wrap: anywhere; line-height: 1.45; }
.title { overflow: hidden; font-size: 14px; text-overflow: ellipsis; white-space: nowrap; }
.state { color: var(--text-dim); font-size: 14px; }
.state.bad { color: var(--danger); }
.action-link { margin-top: 3px; }
.more { margin: 6px 0 0 44px; }
button:disabled { cursor: default; opacity: .5; }
</style>
