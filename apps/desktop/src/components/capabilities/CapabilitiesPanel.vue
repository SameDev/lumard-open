<script setup lang="ts">
import EnaMask from "../voice/EnaMask.vue";
import type { ToolDescriptor } from "@lumard/contracts";

defineProps<{ capabilities: ToolDescriptor[] }>();
const emit = defineEmits<{ refresh: [] }>();
</script>

<template>
  <div class="section-heading page-heading">
    <div>
      <h1><i class="fa-solid fa-wand-magic-sparkles h-icon" aria-hidden="true" />Capacidades</h1>
      <p>Ferramentas realmente registradas no Core neste momento.</p>
    </div>
    <button class="panel-action" type="button" @click="emit('refresh')"><i class="fa-solid fa-rotate" /> Atualizar</button>
  </div>
  <div v-if="capabilities.length" class="capability-list">
    <article v-for="capability in capabilities" :key="capability.name" class="capability-row">
      <span class="capability-icon"><i class="fa-solid fa-wand-magic-sparkles" /></span>
      <div>
        <h2>{{ capability.name }}</h2>
        <p>{{ capability.description }}</p>
        <small>Tempo limite: {{ Math.ceil(capability.timeoutMs / 1000) }} s</small>
      </div>
      <span class="risk-tag" :class="capability.risk">{{ capability.risk === 'read' ? 'Somente leitura' : capability.risk === 'write' ? 'Escrita' : 'Ação sensível' }}</span>
    </article>
  </div>
  <div v-else class="empty-panel page-empty"><EnaMask stage="curious" :size="56" />
    <strong>Nenhuma capacidade carregada</strong>
    <span>Verifique se o Core está conectado.</span>
  </div>
</template>
