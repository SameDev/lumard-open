<script setup lang="ts">
defineProps<{ message: string | null | undefined }>();
</script>

<template>
  <div v-if="message" class="config-alert" role="alert">
    <i class="fa-solid fa-triangle-exclamation" aria-hidden="true" />
    <span>{{ message }}</span>
  </div>
</template>

<style scoped>
.config-alert { display: flex; align-items: flex-start; gap: 10px; padding: 9px 16px; border-bottom: 1px solid #5a3a14; color: #f0c98a; background: #20170b; font-family: var(--font-mono); font-size: 11.5px; line-height: 1.5; }
.config-alert i { margin-top: 2px; color: #e0a24a; }
</style>
