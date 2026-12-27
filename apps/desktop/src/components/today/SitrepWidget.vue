<script setup lang="ts">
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
  <section class="margin-block sitrep" aria-label="Situação e protocolos">
    <h2>
      <span class="h-title"><i class="fa-solid fa-satellite-dish h-icon" aria-hidden="true" />Situação</span>
      <button type="button" class="log-link" :disabled="loading || briefing || runningProtocol" @click="triggerVoiceBriefing">
        <i class="fa-solid" :class="briefing ? 'fa-volume-high fa-beat-fade' : 'fa-volume-low'" aria-hidden="true" /> {{ briefing ? "falando…" : "ouvir" }}
      </button>
    </h2>

    <dl v-if="sitrep" class="sitrep-rows">
      <div class="sitrep-row">
        <dt>git</dt>
        <dd>
          <span class="sitrep-dot" :class="{ open: !dirtyProjects.length }" aria-hidden="true" />
          <span>{{ gitProjectsSummary(dirtyProjects).label }}</span>
          <small v-if="dirtyProjects.length">{{ namesSummary(dirtyProjects) }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>docker</dt>
        <dd>
          <span class="sitrep-dot" :class="{ open: !dockerContainers.length }" aria-hidden="true" />
          <span>{{ dockerSummary(dockerContainers).label }}</span>
          <small v-if="dockerContainers.length">{{ namesSummary(dockerContainers) }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>máquina</dt>
        <dd>
          <span>{{ freeRamLabel }} livres · {{ memoryUsedPercent }}% em uso</span>
          <small>CPU {{ cpuLoadLabel }}{{ cpuHigh ? " · carga alta" : "" }} · ligada há {{ uptime }}</small>
        </dd>
      </div>
      <div class="sitrep-row">
        <dt>aberto</dt>
        <dd>
          <span>{{ pendingLabel }}</span>
        </dd>
      </div>
    </dl>
    <p v-else-if="!error" class="log-quiet">Lendo o estado da máquina…</p>

    <div class="sitrep-protocols" role="group" aria-label="Protocolos de ambiente">
      <button type="button" class="log-link" title="Retoma o Spotify e prepara o ambiente" :disabled="runningProtocol" @click="runProtocol('focus')">protocolo foco</button>
      <button type="button" class="log-link" title="Pausa o som, e audita o git" :disabled="runningProtocol" @click="runProtocol('end_of_day')">encerrar o dia</button>
      <button v-for="protocol in customProtocols" :key="protocol.id" type="button" class="log-link" :title="`Diga: ${protocol.phrases[0] ?? protocol.name}`" :disabled="runningProtocol" @click="runCustomProtocol(protocol.id)">{{ protocol.name.toLowerCase() }}</button>
      <button type="button" class="log-link" title="Containers, CPU, memória e disco" @click="emit('open-infra')">ver infra</button>
    </div>
    <p v-if="runningProtocol" class="sitrep-reply" role="status">Executando…</p>
    <p v-else-if="protocolReply" class="sitrep-reply" role="status">
      {{ protocolReply }}<template v-if="pendingGo"> Aguardando seu GO: {{ pendingGo }}.</template>
    </p>

    <p v-if="error" class="log-error" role="status">{{ error }}</p>

    <footer v-if="updatedAt || spokenBriefing" class="sitrep-foot">
      <time v-if="updatedAt">{{ clockLabel(updatedAt.toISOString()) }}</time>
      <button v-if="spokenBriefing" type="button" class="log-link" :aria-expanded="showBriefing" @click="showBriefing = !showBriefing">
        {{ showBriefing ? "ocultar briefing" : "ver briefing" }}
      </button>
    </footer>
    <p v-if="showBriefing && spokenBriefing" class="sitrep-reply">{{ spokenBriefing }}</p>
  </section>
</template>

<style scoped>
.sitrep {
  margin-top: 34px;
}

.sitrep h2 .log-link {
  font-family: var(--font-ui);
  font-weight: 400;
}

.sitrep-rows {
  display: grid;
  margin: 0 0 14px;
}

.sitrep-row {
  display: grid;
  grid-template-columns: 62px minmax(0, 1fr);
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
  font-family: var(--font-mono);
  font-size: 11px;
}

.sitrep-row dd {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 8px;
  align-items: baseline;
  margin: 0;
  font-size: 13px;
  line-height: 1.4;
}

.sitrep-row dd > span:not(.sitrep-dot) {
  grid-column: 2;
}

.sitrep-row dd > small {
  grid-column: 2;
  overflow-wrap: anywhere;
  color: var(--text-dim);
  font-size: 12px;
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
  font-size: 13px;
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
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
</style>
