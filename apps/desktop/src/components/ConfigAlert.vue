<script setup lang="ts">
defineProps<{ message: string | null | undefined }>();
</script>

<template>
  <div v-if="message" class="config-alert" role="alert">
    <i class="icon-[lucide--triangle-alert]" aria-hidden="true" />
    <span>{{ message }}</span>
  </div>
</template>

<style scoped>
.config-alert { display: flex; align-items: flex-start; gap: 10px; padding: 9px 16px; border-bottom: 1px solid var(--warn-line); color: var(--warn); background: var(--warn-wash); font-family: var(--font-mono); font-size: 14px; line-height: 1.5; }
.config-alert i { margin-top: 2px; color: var(--warn); }
</style>
