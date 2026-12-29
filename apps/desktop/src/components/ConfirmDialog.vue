<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { confirmState, resolveConfirm } from "../lib/confirm.js";

const dialogEl = ref<HTMLDivElement | null>(null);

watch(() => confirmState.open, (open) => {
  if (open) void nextTick(() => dialogEl.value?.focus());
});
</script>

<template>
  <Transition name="confirm">
    <div v-if="confirmState.open" class="modal-backdrop confirm-backdrop" @click.self="resolveConfirm(false)">
      <div ref="dialogEl" class="confirm-dialog" :class="{ danger: confirmState.danger }" role="alertdialog" aria-modal="true" :aria-label="confirmState.title" tabindex="-1" @keydown.esc="resolveConfirm(false)">
        <div class="confirm-icon"><i :class="confirmState.danger ? 'icon-[lucide--triangle-alert]' : 'icon-[lucide--circle-question-mark]'" /></div>
        <h2>{{ confirmState.title }}</h2>
        <p>{{ confirmState.message }}</p>
        <div class="confirm-actions">
          <button type="button" class="panel-action" @click="resolveConfirm(false)">{{ confirmState.cancelLabel }}</button>
          <button type="button" :class="['panel-action', confirmState.danger ? 'confirm-danger-action' : 'primary-action']" @click="resolveConfirm(true)">{{ confirmState.confirmLabel }}</button>
        </div>
      </div>
    </div>
  </Transition>
</template>
