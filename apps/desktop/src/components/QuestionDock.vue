<script setup lang="ts">
import { t } from "../i18n/index.js";
import { computed, reactive, ref } from "vue";
import type { ChatQuestion } from "@lumard/contracts";
import { formatAnswers, type QuestionAnswer } from "../lib/questions.js";

const props = defineProps<{ questions: ChatQuestion[] }>();
const emit = defineEmits<{ submit: [text: string]; dismiss: [] }>();

const step = ref(0);
const answers = reactive<QuestionAnswer[]>(props.questions.map(() => ({ picked: [], other: "" })));
const question = computed(() => props.questions[step.value]);
const answer = computed(() => answers[step.value]);
const isLast = computed(() => step.value === props.questions.length - 1);
const answered = computed(() => (answer.value?.picked.length ?? 0) > 0 || Boolean(answer.value?.other.trim()));

function advance() {
  if (!answered.value) return;
  if (isLast.value) emit("submit", formatAnswers(props.questions, answers));
  else step.value += 1;
}

function pick(label: string) {
  const current = answer.value;
  if (!current) return;
  if (question.value?.multiSelect) {
    current.picked = current.picked.includes(label) ? current.picked.filter((item) => item !== label) : [...current.picked, label];
    return;
  }
  current.picked = [label];
  current.other = "";
  if (!isLast.value) step.value += 1;
}

function onOtherInput() {
  if (!question.value?.multiSelect && answer.value?.other.trim()) answer.value.picked = [];
}

function onKeydown(event: KeyboardEvent) {
  if (event.target instanceof HTMLInputElement) return;
  const index = Number(event.key) - 1;
  const option = question.value?.options[index];
  if (option) { event.preventDefault(); pick(option.label); }
  if (event.key === "Escape") emit("dismiss");
}
</script>

<template>
  <section class="question-dock" tabindex="-1" :aria-label="t('questions.label')" @keydown="onKeydown">
    <header>
      <span class="question-step">{{ question?.header ?? t("questions.title") }} · {{ step + 1 }}/{{ questions.length }}</span>
      <button type="button" class="question-close" :aria-label="t('questions.dismissLabel')" :title="t('questions.dismiss')" @click="emit('dismiss')"><i class="icon-[lucide--x]" /></button>
    </header>
    <p class="question-text">{{ question?.question }}</p>
    <div class="question-options">
      <button v-for="(option, index) in question?.options" :key="option.label" type="button" :class="{ picked: answer?.picked.includes(option.label) }" :aria-pressed="answer?.picked.includes(option.label)" @click="pick(option.label)">
        <kbd>{{ index + 1 }}</kbd>
        <span>{{ option.label }}<small v-if="option.description">{{ option.description }}</small></span>
      </button>
    </div>
    <footer>
      <input v-if="answer" v-model="answer.other" type="text" maxlength="400" :placeholder="t('questions.otherPlaceholder')" :aria-label="t('questions.other')" @input="onOtherInput" @keydown.enter.prevent="advance" />
      <button v-if="step > 0" type="button" class="secondary" @click="step -= 1">{{ t("questions.back") }}</button>
      <button v-if="isLast || question?.multiSelect || answer?.other.trim()" type="button" :disabled="!answered" @click="advance">{{ isLast ? t("common.send") : t("questions.next") }}</button>
    </footer>
  </section>
</template>
