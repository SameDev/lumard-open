<script setup lang="ts">
import { t } from "../i18n/index.js";
import { onMounted, ref } from "vue";
import type { IntegrationsStatusResponse } from "@lumard/contracts";
import { request } from "../lib/api.js";

const status = ref<IntegrationsStatusResponse | null>(null);
const error = ref("");

async function load() {
  error.value = "";
  try {
    status.value = await request<IntegrationsStatusResponse>("/v1/integrations/status");
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : t("integrations.loadFailed");
  }
}

onMounted(load);
</script>

<template>
  <section class="settings-section integrations-panel">
    <div>
      <h2>{{ t("integrations.title") }}</h2>
      <p>{{ t("integrations.introBefore") }} <code>.env</code> {{ t("integrations.introAfter") }}</p>
    </div>
    <p v-if="error" class="form-error">{{ error }}</p>
    <div v-if="status" class="integration-grid">
      <div v-for="item in status.integrations" :key="item.id" class="integration-row">
        <span>{{ item.label }}</span>
        <small v-if="!item.configured" class="environment-name">{{ item.env.join(" · ") }}</small>
        <span class="provider-status" :class="{ configured: item.configured }">{{ item.configured ? t("integrations.configured") : t("integrations.notConfigured") }}</span>
      </div>
    </div>
  </section>
</template>

<style scoped>
.integration-grid { display: grid; gap: 1px; margin-top: 12px; }
.integration-row { display: flex; align-items: center; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--hairline); font-size: 14px; }
.integration-row > span:first-child { flex: 1; min-width: 0; }
</style>
