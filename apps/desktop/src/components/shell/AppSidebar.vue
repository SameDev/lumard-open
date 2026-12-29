<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed } from "vue";
import { useMission } from "../../composables/useMission.js";
import type { NavKey } from "../../lib/nav.js";
import type { EleMood } from "../../lib/voiceStage.js";
import BrandMark from "../BrandMark.vue";
import EleCompanion from "../mascot/EleCompanion.vue";

export interface NavItem { key: NavKey; icon: string; count?: number; urgent?: boolean }

const props = defineProps<{ items: NavItem[]; active: NavKey; collapsed: boolean; localControl: boolean; connected: boolean; retrying: boolean; mood: EleMood; mascot: boolean }>();
const emit = defineEmits<{ select: [key: NavKey]; toggle: []; retry: [] }>();

const { mission } = useMission(() => props.localControl);
const waitingAgents = computed(() => mission.value.needsYou.length);
const entries = computed(() => props.items.map((item) => (item.key === "agents" ? { ...item, count: waitingAgents.value, urgent: true } : item)));
</script>

<template>
  <aside class="sidebar" :class="{ collapsed }">
    <div class="brand"><BrandMark class="brand-mark" /><span class="wide">Lumard</span></div>
    <nav :aria-label="t('sidebar.navigation')">
      <button v-for="item in entries" :key="item.key" type="button" class="nav-item" :aria-current="active === item.key ? 'page' : undefined" :title="t(`nav.${item.key}`)" @click="emit('select', item.key)">
        <i :class="item.icon" aria-hidden="true" />
        <span class="wide">{{ t(`nav.${item.key}`) }}</span>
        <b v-if="item.count" class="wide" :class="{ urgent: item.urgent }" :aria-label="item.urgent ? t('sidebar.waiting', { count: item.count }) : `${item.count}`">{{ item.count }}</b>
      </button>
    </nav>
    <footer>
      <EleCompanion v-if="mascot" class="mascot" :base="!connected ? 'offline' : waitingAgents ? 'alert' : mood" :size="56" :reactive="connected" side="top" talk />
      <button v-if="!connected" type="button" class="core offline" :disabled="retrying" @click="emit('retry')"><i class="icon-[lucide--refresh-cw]" :class="{ spin: retrying }" aria-hidden="true" /><span class="wide">{{ retrying ? t("sidebar.reconnecting") : t("sidebar.reconnect") }}</span></button>
      <span v-else class="core wide" role="status">{{ t("sidebar.connected") }}</span>
      <button type="button" class="nav-item fold" :aria-label="collapsed ? t('sidebar.expand') : t('sidebar.collapse')" @click="emit('toggle')"><i :class="collapsed ? 'icon-[lucide--panel-left-open]' : 'icon-[lucide--panel-left-close]'" aria-hidden="true" /><span class="wide">{{ t("common.collapse") }}</span></button>
    </footer>
  </aside>
</template>

<style scoped>
.sidebar { display: flex; flex: 0 0 216px; flex-direction: column; width: 216px; min-height: 0; padding: 0 12px 12px; overflow: visible; border-right: 1px solid var(--hairline); background: var(--surface-0); }
.brand { display: flex; flex: none; align-items: center; gap: 11px; height: 64px; padding: 0 10px; font-size: 17px; font-weight: 600; letter-spacing: -.01em; }
.brand-mark { flex: none; width: 22px; height: 23px; }
nav { display: grid; align-content: start; gap: 1px; min-height: 0; overflow: hidden auto; }
.nav-item { display: flex; align-items: center; gap: 11px; width: 100%; height: 36px; padding: 0 10px; border-radius: var(--r-xs); color: var(--text-dim); background: none; cursor: pointer; text-align: left; }
.nav-item i { flex: none; font-size: 15px; }
.nav-item:hover { color: var(--text); background: var(--hairline); }
.nav-item[aria-current] { color: var(--bg); background: var(--text); font-weight: 500; }
.nav-item b { margin-left: auto; font-weight: 500; font-variant-numeric: tabular-nums; }
.nav-item b.urgent { min-width: 22px; padding: 0 6px; border-radius: var(--r-xs); color: var(--turn-ink); background: var(--turn); text-align: center; }
footer { display: grid; justify-items: start; gap: 8px; margin-top: auto; padding-top: 12px; }
.mascot { margin-left: 10px; }
.core { display: flex; align-items: center; gap: 8px; padding: 0 10px; color: var(--text-dim); background: none; font-size: 14px; text-align: left; }
.core.offline { height: 36px; color: var(--danger); cursor: pointer; }
.collapsed { flex-basis: 58px; width: 58px; padding-inline: 8px; }
.collapsed .wide { display: none; }
.mascot :deep(.ele-bubble) { max-width: 182px; }
.collapsed .mascot { margin-left: 0; }
.collapsed .mascot :deep(.ele-bubble) { position: absolute; width: 1px; max-width: 1px; height: 1px; padding: 0; overflow: hidden; border: 0; clip-path: inset(50%); }
.collapsed .mascot :deep(svg) { width: 40px; height: 34px; }
@media (max-width: 1100px) {
  .sidebar { flex-basis: 58px; width: 58px; padding-inline: 8px; }
  .wide, .fold { display: none; }
  .mascot { margin-left: 0; }
  .mascot :deep(.ele-bubble) { position: absolute; width: 1px; max-width: 1px; height: 1px; padding: 0; overflow: hidden; border: 0; clip-path: inset(50%); }
  .mascot :deep(svg) { width: 40px; height: 34px; }
}
@media (max-width: 700px) {
  .sidebar { flex: none; order: 2; width: 100%; padding: 5px 8px; border-right: 0; border-top: 1px solid var(--hairline); }
  .brand, footer { display: none; }
  nav { display: flex; overflow: auto hidden; }
  .nav-item { flex: 1 0 52px; justify-content: center; height: 44px; }
}
</style>
