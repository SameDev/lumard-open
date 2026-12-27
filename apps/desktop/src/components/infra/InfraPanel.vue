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
.hud {
  --cut: 14px;
  position: relative;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  background: var(--hairline-strong);
  clip-path: polygon(0 0, calc(100% - var(--cut)) 0, 100% var(--cut), 100% 100%, var(--cut) 100%, 0 calc(100% - var(--cut)));
}

.hud::before {
  content: "";
  position: absolute;
  inset: 1px;
  background: var(--surface-0);
  clip-path: polygon(0 0, calc(100% - var(--cut) + 1px) 0, 100% calc(var(--cut) - 1px), 100% 100%, calc(var(--cut) - 1px) 100%, 0 calc(100% - var(--cut) + 1px));
}

.hud-head,
.hud-body {
  position: relative;
}

.hud-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 22px 8px 14px;
  border-bottom: 1px solid var(--rule);
}

.hud-head h2 {
  display: flex;
  align-items: center;
  gap: 9px;
  margin: 0;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.16em;
  text-transform: uppercase;
}

.hud-tab {
  width: 16px;
  height: 8px;
  background: var(--accent);
  clip-path: polygon(0 0, 100% 0, calc(100% - 4px) 100%, 0 100%);
}

.hud-meta {
  color: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.hud-body {
  padding: 16px 18px 20px;
}
</style>
