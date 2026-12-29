<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { chatTitle } from "../../lib/chatTitle.js";
import { computed } from "vue";
import type { Session } from "@lumard/contracts";

const props = defineProps<{ sessions: Session[]; activeId: string; selecting: boolean; selectedIds: Set<string>; open: boolean }>();
const emit = defineEmits<{ select: [session: Session]; check: [id: string]; create: []; delete: [session: Session]; "toggle-selecting": []; "toggle-all": []; "delete-selected": []; close: [] }>();

const dayMs = 86_400_000;
const groups = computed(() => {
  const today = new Date().setHours(0, 0, 0, 0);
  const named = [
    { title: t("common.today"), from: today },
    { title: t("common.yesterday"), from: today - dayMs },
    { title: t("chat.last7Days"), from: today - 7 * dayMs },
    { title: t("chat.older"), from: Number.NEGATIVE_INFINITY }
  ];
  return named
    .map(({ title, from }, index) => {
      const until = named[index - 1]?.from ?? Number.POSITIVE_INFINITY;
      return { title, items: props.sessions.filter((item) => { const at = Date.parse(item.startedAt); return at >= from && at < until; }) };
    })
    .filter((group) => group.items.length);
});
const allSelected = computed(() => props.sessions.length > 0 && props.selectedIds.size === props.sessions.length);
</script>

<template>
  <aside class="history" :class="{ open }" :aria-label="t('chat.historyLabel')">
    <header>
      <h2>{{ t("nav.chats") }}</h2>
      <button type="button" class="action-primary" @click="emit('create')">{{ t("chat.new") }}</button>
      <button type="button" class="icon-button close" :aria-label="t('chat.closeHistory')" @click="emit('close')"><i class="icon-[lucide--x]" /></button>
    </header>
    <div class="scroll">
      <section v-for="group in groups" :key="group.title">
        <h3>{{ group.title }}</h3>
        <div v-for="item in group.items" :key="item.id" class="entry" :class="{ checked: selectedIds.has(item.id) }">
          <button type="button" class="open-entry" :aria-current="!selecting && item.id === activeId ? 'true' : undefined" :aria-pressed="selecting ? selectedIds.has(item.id) : undefined" @click="selecting ? emit('check', item.id) : emit('select', item)">
            <i v-if="selecting" :class="selectedIds.has(item.id) ? 'icon-[lucide--square-check]' : 'icon-[lucide--square]'" aria-hidden="true" />
            <span><b>{{ chatTitle(item.title) }}</b><small v-if="item.summary && item.summary !== item.title">{{ item.summary }}</small></span>
          </button>
          <button v-if="!selecting" type="button" class="icon-button remove" :aria-label="t('chat.deleteNamed', { title: chatTitle(item.title) })" :title="t('chat.deleteChat')" @click="emit('delete', item)"><i class="icon-[lucide--trash-2]" /></button>
        </div>
      </section>
      <p v-if="!sessions.length" class="none">{{ t("chat.noGeneral") }}</p>
    </div>
    <footer v-if="sessions.length">
      <template v-if="selecting">
        <button type="button" class="action-link" @click="emit('toggle-all')">{{ allSelected ? t("chat.clearSelection") : t("chat.selectAll") }}</button>
        <button type="button" class="action-link danger" :disabled="!selectedIds.size" @click="emit('delete-selected')">{{ t("chat.deleteCount", { count: selectedIds.size || "" }) }}</button>
      </template>
      <button type="button" class="action-link" :aria-pressed="selecting" @click="emit('toggle-selecting')">{{ selecting ? t("common.cancel") : t("chat.selectMany") }}</button>
    </footer>
  </aside>
</template>

<style scoped>
.history { display: flex; flex: 0 0 272px; flex-direction: column; min-width: 0; min-height: 0; border-right: 1px solid var(--hairline); background: var(--bg); }
header { display: flex; flex: none; align-items: center; gap: 8px; height: 64px; padding: 0 16px 0 22px; }
h2 { flex: 1; margin: 0; font-size: 17px; font-weight: 600; }
header .action-primary { height: 34px; padding: 0 13px; }
.close { display: none; }
.scroll { flex: 1; min-height: 0; padding: 0 12px 16px; overflow: auto; }
h3 { margin: 0; padding: 14px 10px 5px; color: var(--text-dim); font-size: 14px; font-weight: 500; letter-spacing: 0; }
.entry { position: relative; }
.open-entry { display: flex; align-items: flex-start; gap: 9px; width: 100%; padding: 8px 10px; border-radius: var(--r-xs); color: inherit; background: none; cursor: pointer; text-align: left; }
.open-entry > span { min-width: 0; }
.open-entry i { flex: none; margin-top: 3px; color: var(--text-dim); }
.open-entry:hover { background: var(--surface-1); }
.open-entry[aria-current] { background: var(--surface-0); box-shadow: inset 0 0 0 1px var(--hairline-strong); }
b, small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
b { font-weight: 500; }
small { color: var(--text-dim); font-size: 14px; }
.remove { position: absolute; top: 6px; right: 6px; opacity: 0; background: var(--bg); }
.entry:hover .remove, .remove:focus-visible { opacity: 1; }
.none { padding: 0 10px; color: var(--text-dim); }
footer { display: flex; flex: none; gap: 16px; padding: 12px 22px; border-top: 1px solid var(--hairline); }
.danger { color: var(--danger); }
@media (max-width: 1100px) {
  .history { position: absolute; z-index: 20; inset: 0 auto 0 0; width: min(300px, 88%); transform: translateX(-101%); visibility: hidden; transition: transform .2s var(--ease), visibility .2s; }
  .history.open { transform: none; visibility: visible; }
  .close { display: grid; }
}
@media (prefers-reduced-motion: reduce) { .history { transition: none; } }
</style>
