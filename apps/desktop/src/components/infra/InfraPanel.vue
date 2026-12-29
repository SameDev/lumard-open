<script setup lang="ts">
defineProps<{ title: string; meta?: string }>();
</script>

<template>
  <section class="hud" :aria-label="title">
    <header class="hud-head">
      <h2><i class="hud-tab" aria-hidden="true" />{{ title }}</h2>
      <span v-if="meta" class="hud-meta">{{ meta }}</span>
    </header>
    <div class="hud-body"><slot /></div>
  </section>
</template>

<style scoped>
.hud { min-width: 0; }
.hud-head { display: flex; align-items: baseline; justify-content: space-between; gap: 16px; padding-bottom: 10px; border-bottom: 1px solid var(--text); }
.hud-head h2 { margin: 0; font-size: 17px; font-weight: 600; letter-spacing: -.01em; }
.hud-tab { display: none; }
.hud-meta { color: var(--text-dim); font-size: 14px; font-variant-numeric: tabular-nums; }
.hud-body { min-width: 0; padding-top: 14px; }
</style>
