<script setup lang="ts">
import { t } from "../../i18n/index.js";
import Ele from "../mascot/Ele.vue";
import type { ToolDescriptor } from "@lumard/contracts";

defineProps<{ capabilities: ToolDescriptor[] }>();
const emit = defineEmits<{ refresh: [] }>();
</script>

<template>
  <div class="section-heading page-heading">
    <div>
      <h1>{{ t("settings.capabilities") }}</h1>
      <p>{{ t("capabilities.intro") }}</p>
    </div>
    <button class="panel-action" type="button" @click="emit('refresh')"><i class="icon-[lucide--refresh-cw]" /> {{ t("common.refresh") }}</button>
  </div>
  <div v-if="capabilities.length" class="capability-list">
    <article v-for="capability in capabilities" :key="capability.name" class="capability-row">
      <span class="capability-icon"><i class="icon-[lucide--wand-sparkles]" /></span>
      <div>
        <h2>{{ capability.name }}</h2>
        <p>{{ capability.description }}</p>
        <small>{{ t("capabilities.timeout", { seconds: Math.ceil(capability.timeoutMs / 1000) }) }}</small>
      </div>
      <span class="risk-tag" :class="capability.risk">{{ capability.risk === 'read' ? t("capabilities.read") : capability.risk === 'write' ? t("capabilities.write") : t("capabilities.dangerous") }}</span>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><Ele mood="curious" :size="56" />
    <strong>{{ t("capabilities.empty") }}</strong>
    <span>{{ t("capabilities.emptyHint") }}</span>
  </div>
</template>
