<script setup lang="ts">
import { t } from "../i18n/index.js";
import { modelPurpose, modelSelectable } from "../lib/modelPurpose.js";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";

type ModelOption = { value: string; label: string; providerId?: string; model?: string };

const props = defineProps<{ options: ModelOption[]; modelValue: string; disabled?: boolean; placeholder?: string }>();
const emit = defineEmits<{ (event: "update:modelValue", value: string): void }>();

const open = ref(false);
const dropUp = ref(false);
const root = ref<HTMLDivElement | null>(null);

function providerHeading(option: ModelOption): string {
  const separatorIndex = option.label.indexOf(" · ");
  return separatorIndex === -1 ? option.label : option.label.slice(0, separatorIndex);
}

function modelLabel(option: ModelOption): string {
  if (option.model) return option.model;
  const separatorIndex = option.label.indexOf(" · ");
  return separatorIndex === -1 ? option.label : option.label.slice(separatorIndex + 3);
}

const groups = computed(() => {
  const byKey = new Map<string, { heading: string; items: ModelOption[] }>();
  for (const option of props.options) {
    const key = option.providerId ?? providerHeading(option);
    const group = byKey.get(key);
    if (group) group.items.push(option);
    else byKey.set(key, { heading: providerHeading(option), items: [option] });
  }
  return [...byKey.values()];
});

function toggle() {
  if (props.disabled) return;
  if (!open.value) {
    const rect = root.value?.getBoundingClientRect();
    dropUp.value = Boolean(rect && window.innerHeight - rect.bottom < 320);
  }
  open.value = !open.value;
}

function select(value: string) {
  emit("update:modelValue", value);
  open.value = false;
}

function onDocumentPointerDown(event: PointerEvent) {
  if (open.value && !root.value?.contains(event.target as Node)) open.value = false;
}

onMounted(() => { document.addEventListener("pointerdown", onDocumentPointerDown); });
onBeforeUnmount(() => { document.removeEventListener("pointerdown", onDocumentPointerDown); });
</script>

<template>
  <div ref="root" class="model-select" :class="{ disabled, open }" @keydown.esc="open = false">
    <div tabindex="0" role="button" :aria-expanded="open" class="model-select-trigger" @click="toggle" @keydown.enter.prevent="toggle" @keydown.space.prevent="toggle">
      <span>{{ options.find((option) => option.value === modelValue)?.label ?? placeholder ?? t("models.select") }}</span>
      <i class="icon-[lucide--chevron-down]" />
    </div>
    <ul v-if="open" class="model-select-menu" :class="{ 'drop-up': dropUp }">
      <li v-if="!options.length" class="model-select-empty">{{ t("models.none") }}</li>
      <template v-for="group in groups" :key="group.heading">
        <li class="model-select-group-heading">{{ group.heading }}</li>
        <li v-for="option in group.items" :key="option.value">
          <button type="button" :disabled="!modelSelectable(modelLabel(option))" :title="modelPurpose(modelLabel(option)).detail" :class="{ selected: option.value === modelValue }" @click="select(option.value)"><span>{{ modelLabel(option) }}</span><small class="model-purpose" :title="modelPurpose(modelLabel(option)).detail">{{ modelPurpose(modelLabel(option)).label }}</small></button>
        </li>
      </template>
    </ul>
  </div>
</template>
