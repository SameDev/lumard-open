<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, ref } from "vue";
import type { Confirmation } from "@lumard/contracts";
import { pageError } from "../../lib/pageError.js";
import { decisionSize, expiryText, readDecision } from "../../lib/decision.js";
import Ele from "../mascot/Ele.vue";

const props = defineProps<{ pending: Confirmation[]; compact?: boolean; mascot?: boolean }>();
const emit = defineEmits<{ confirm: [confirmation: Confirmation]; reject: [id: string]; "see-all": [] }>();

const decided = ref<{ item: Confirmation; approved: boolean } | null>(null);
const current = computed(() => props.pending[0]);
const text = computed(() => readDecision(current.value?.description ?? "", current.value?.toolName ?? ""));
const settledText = computed(() => readDecision(decided.value?.item.description ?? "", decided.value?.item.toolName ?? ""));
const settledRest = computed(() => settledText.value.fields.filter((field) => !settledText.value.title.includes(field.value)).map((field) => `${field.name}: ${field.value}`).join(", "));
const settled = computed(() => (decided.value && !props.pending.some((item) => item.id === decided.value?.item.id) ? decided.value : null));

function approve(item: Confirmation) {
  decided.value = { item, approved: true };
  emit("confirm", item);
}

function refuse(item: Confirmation) {
  decided.value = { item, approved: false };
  emit("reject", item.id);
}
</script>

<template>
  <section v-if="current" class="decision" :class="[{ compact }, `size-${decisionSize(text.title)}`]" :aria-label="t('decision.label')" aria-live="polite">
    <div class="ask">
      <p>{{ t("decision.waiting") }}</p>
      <h2>{{ text.title }}</h2>
      <p v-if="text.warning" class="warning">{{ text.warning }}</p>
      <dl v-if="text.fields.length"><div v-for="field in text.fields" :key="field.name"><dt>{{ field.name }}</dt><dd>{{ field.value }}</dd></div></dl>
    </div>
    <div class="acts">
      <Ele v-if="mascot" class="perch" mood="alert" :size="70" talk />
      <button type="button" @click="refuse(current)">{{ t("common.reject") }}</button>
      <button v-if="current.risk === 'dangerous'" type="button" class="go" @click="emit('confirm', current)">{{ t("decision.reviewAndApprove") }}</button>
      <button v-else type="button" class="go" @click="approve(current)">{{ t("common.approve") }}</button>
    </div>
    <div class="facts">
      <span>{{ current.risk === "dangerous" ? t("decision.dangerous") : t("decision.nothingRan") }}</span>
      <span>{{ t("decision.action") }} <code>{{ current.toolName }}</code></span>
      <span>{{ expiryText(current.expiresAt, Date.now()) }}</span>
      <button v-if="pending.length > 1" type="button" @click="emit('see-all')">{{ t("decision.seeAll", { count: pending.length }) }}</button>
      <span v-if="pageError" role="alert">{{ pageError }}</span>
    </div>
  </section>
  <section v-else-if="settled" class="settled" :class="{ compact }" role="status">
    <p>{{ settled.approved ? t("decision.approved") : t("decision.rejected") }}</p>
    <h2>{{ settledText.title.replace(/\?$/, "") }} <span v-if="settledRest">{{ settledRest }}</span></h2>
    <p v-if="pageError" class="failed" role="alert">{{ pageError }}</p>
  </section>
</template>

<style scoped>
.decision { position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 20px 48px; align-items: end; padding: 32px var(--page-x) 36px; color: var(--turn-ink); background: var(--turn); }
.decision p { margin: 0; font-size: 16px; font-weight: 500; }
h2 { margin: 10px 0 0; max-width: 20ch; font-size: 46px; font-weight: 600; line-height: 1.06; letter-spacing: -.032em; text-wrap: balance; overflow-wrap: anywhere; }
.size-medium h2 { max-width: 34ch; font-size: 30px; line-height: 1.16; letter-spacing: -.024em; }
.size-long h2 { max-width: 64ch; max-height: 9.6em; overflow: auto; font-size: 20px; font-weight: 500; line-height: 1.35; letter-spacing: -.01em; text-wrap: pretty; }
.decision .warning { margin-top: 10px; max-width: 60ch; }
dl { display: grid; grid-template-columns: minmax(80px, max-content) minmax(0, 1fr); gap: 4px 20px; max-width: 72ch; max-height: 180px; margin: 16px 0 0; overflow: auto; }
dl div { display: contents; }
dt { font-weight: 500; }
dd { margin: 0; font: 14px/1.55 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
.perch { position: absolute; right: 13px; bottom: calc(100% - 1px); }
.acts { position: relative; display: flex; gap: 10px; }
.acts > button:not(.perch) { height: 44px; padding: 0 20px; border: 1px solid var(--turn-ink); border-radius: var(--r-xs); color: inherit; background: none; cursor: pointer; font-weight: 500; white-space: nowrap; transition: transform .12s var(--ease); }
.acts > button:not(.perch):hover { background: rgb(0 0 0 / .1); }
.acts > button:not(.perch):active { transform: scale(.98); }
.acts > .go:not(.perch), .acts > .go:not(.perch):hover { color: #fff; background: var(--turn-ink); }
.acts > .go:not(.perch):hover { background: #000; }
.facts { grid-column: 1 / -1; display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 32px; padding-top: 14px; border-top: 1px solid var(--turn-ink); font-weight: 500; }
.facts code { font: 14px var(--font-mono); }
.facts button { padding: 0; color: inherit; background: none; cursor: pointer; font-weight: 500; text-decoration: underline; text-underline-offset: 3px; }
.decision :focus-visible { outline-color: var(--turn-ink); }
.compact { margin-top: 24px; padding: 22px 24px 24px; }
.decision.compact h2 { max-width: 40ch; font-size: 24px; line-height: 1.2; letter-spacing: -.02em; }
.decision.compact.size-long h2 { font-size: 17px; }
.settled { padding: 18px var(--page-x); border-block: 1px solid var(--hairline); }
.settled p { margin: 0; color: var(--text-dim); }
.settled .failed { margin-top: 6px; color: var(--danger); }
.settled h2 span { color: var(--text-dim); font-weight: 400; }
.settled h2 { max-width: 80ch; margin-top: 2px; font-size: 20px; line-height: 1.3; letter-spacing: -.015em; }
@media (max-width: 1100px) { .size-short h2 { font-size: 38px; } }
@media (max-width: 700px) {
  .decision { grid-template-columns: minmax(0, 1fr); padding-block: 24px; }
  .size-short h2 { font-size: 32px; }
  .size-medium h2 { font-size: 24px; }
  .perch { display: none; }
  .facts { grid-row: 2; }
  .acts > button:not(.perch) { flex: 1; }
}
@media (prefers-reduced-motion: reduce) { .acts > button:not(.perch) { transition: none; } }
</style>
