<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { onMounted, onUnmounted, ref, watch } from "vue";
import { dockerSummary, gitProjectsSummary, namesSummary, useSitrep } from "../../composables/useSitrep.js";
import { clockLabel } from "../../composables/useToday.js";

const props = defineProps<{ refreshKey: unknown }>();

const {
  sitrep,
  loading,
  runningProtocol,
  briefing,
  error,
  dirtyProjects,
  dockerContainers,
  freeRamLabel,
  cpuLoadLabel,
  memoryUsedPercent,
  cpuHigh,
  pendingLabel,
  pendingGo,
  protocolReply,
  customProtocols,
  runCustomProtocol,
  uptime,
  updatedAt,
  spokenBriefing,
  triggerVoiceBriefing,
  runProtocol,
  refresh,
  start,
  stop
} = useSitrep();

const emit = defineEmits<{ "open-infra": [] }>();

const showBriefing = ref(false);

watch(() => props.refreshKey, refresh);
onMounted(start);
onUnmounted(stop);
</script>

<template>
  <section class="ruled sitrep" :aria-label="t('sitrep.label')">
    <header>
      <h2>{{ t("sitrep.title") }}</h2>
      <button type="button" class="action-link" :disabled="loading || briefing || runningProtocol" @click="triggerVoiceBriefing">
        <i :class="briefing ? 'icon-[lucide--volume-2] pulse' : 'icon-[lucide--volume-1]'" aria-hidden="true" /> {{ briefing ? t("sitrep.speaking") : t("sitrep.listen") }}
      </button>
    </header>

    <dl v-if="sitrep" class="sitrep-rows">
      <div class="sitrep-row">
        <dt>Git</dt>
        <dd>
          <span class="sitrep-dot" :class="{ open: !dirtyProjects.length }" aria-hidden="true" />
          <span>{{ gitProjectsSummary(dirtyProjects).label }}</span>
          <small v-if="dirtyProjects.length">{{ namesSummary(dirtyProjects) }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>Docker</dt>
        <dd>
          <span class="sitrep-dot" :class="{ open: !dockerContainers.length }" aria-hidden="true" />
          <span>{{ dockerSummary(dockerContainers).label }}</span>
          <small v-if="dockerContainers.length">{{ namesSummary(dockerContainers) }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>{{ t("sitrep.machine") }}</dt>
        <dd>
          <span>{{ t("sitrep.memoryLine", { free: freeRamLabel, percent: memoryUsedPercent }) }}</span>
          <small>{{ t("sitrep.cpuLine", { load: cpuLoadLabel, high: cpuHigh ? t("sitrep.highLoad") : "", uptime }) }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>{{ t("sitrep.open") }}</dt>
        <dd>
          <span>{{ pendingLabel }}</span>
        </dd>
      </div>
    </dl>
    <p v-else-if="!error" class="log-quiet">{{ t("sitrep.reading") }}</p>

    <div class="sitrep-protocols" role="group" :aria-label="t('sitrep.protocols')">
      <button type="button" class="action-link" :title="t('sitrep.focusHint')" :disabled="runningProtocol" @click="runProtocol('focus')">{{ t("sitrep.focusProtocol") }}</button>
      <button type="button" class="action-link" :title="t('sitrep.endOfDayHint')" :disabled="runningProtocol" @click="runProtocol('end_of_day')">{{ t("sitrep.endOfDay") }}</button>
      <button v-for="protocol in customProtocols" :key="protocol.id" type="button" class="action-link" :title="t('sitrep.say', { phrase: protocol.phrases[0] ?? protocol.name })" :disabled="runningProtocol" @click="runCustomProtocol(protocol.id)">{{ protocol.name }}</button>
      <button type="button" class="action-link" :title="t('sitrep.infraHint')" @click="emit('open-infra')">{{ t("sitrep.seeInfra") }}</button>
    </div>
    <p v-if="runningProtocol" class="sitrep-reply" role="status">{{ t("sitrep.running") }}</p>
    <p v-else-if="protocolReply" class="sitrep-reply" role="status">
      {{ protocolReply }}<template v-if="pendingGo">{{ t("sitrep.awaiting", { count: pendingGo }) }}</template>
    </p>

    <p v-if="error" class="log-error" role="status">{{ error }}</p>

    <footer v-if="updatedAt || spokenBriefing" class="sitrep-foot">
      <time v-if="updatedAt">{{ clockLabel(updatedAt.toISOString()) }}</time>
      <button v-if="spokenBriefing" type="button" class="action-link" :aria-expanded="showBriefing" @click="showBriefing = !showBriefing">
        {{ showBriefing ? t("sitrep.hideBriefing") : t("sitrep.showBriefing") }}
      </button>
    </footer>
    <p v-if="showBriefing && spokenBriefing" class="sitrep-reply">{{ spokenBriefing }}</p>
  </section>
</template>

<style scoped>
.sitrep {
  min-width: 0;
}

.sitrep-rows {
  display: grid;
  margin: 0 0 14px;
}

.sitrep-row:first-child {
  border-top: 0;
}

.sitrep-row {
  display: grid;
  grid-template-columns: 76px minmax(0, 1fr);
  gap: 10px;
  padding: 9px 0;
  border-top: 1px solid var(--rule);
}

.sitrep-row:last-child {
  border-bottom: 1px solid var(--rule);
}

.sitrep-row dt {
  padding-top: 2px;
  color: var(--text-faint);
  font-size: 14px;
}

.sitrep-row dd {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 8px;
  align-items: baseline;
  margin: 0;
  font-size: 15px;
  line-height: 1.4;
}

.sitrep-row dd > span:not(.sitrep-dot) {
  grid-column: 2;
}

.sitrep-row dd > small {
  grid-column: 2;
  overflow-wrap: anywhere;
  color: var(--text-dim);
  font-size: 14px;
}

.sitrep-row dd:not(:has(.sitrep-dot)) > span,
.sitrep-row dd:not(:has(.sitrep-dot)) > small {
  grid-column: 1 / -1;
}

.sitrep-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text);
}

.sitrep-dot.open {
  background: transparent;
  box-shadow: inset 0 0 0 1px var(--stone);
}

.sitrep-protocols {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 18px;
}

.sitrep-reply {
  margin: 10px 0 0;
  color: var(--text-dim);
  font-size: 15px;
  line-height: 1.45;
}

.sitrep-foot {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-top: 12px;
}

.sitrep-foot time {
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
</style>
