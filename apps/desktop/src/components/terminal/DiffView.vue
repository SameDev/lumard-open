<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed } from "vue";
import { diffLineClass, splitDiff } from "../../lib/agentReview.js";
import { languageForPath } from "../../lib/codeBlock.js";
import { highlightDiff } from "../../lib/diffHighlight.js";

const props = defineProps<{ text: string; truncated: boolean; split: boolean; path: string; canDiscard?: boolean }>();
const emit = defineEmits<{ discardHunk: [index: number] }>();

const rows = computed(() => splitDiff(props.text));
const canSplit = computed(() => rows.value.some((row) => row.kind === "hunk"));
const lines = computed(() => props.text.split("\n"));
const language = computed(() => languageForPath(props.path));
const html = computed(() => highlightDiff(props.text, language.value));
const side = (line: number | undefined, fallback: string) => (line === undefined ? fallback : html.value[line] ?? fallback);
const hunkIndex = (rowIndex: number) => rows.value.slice(0, rowIndex).filter((row) => row.kind === "hunk").length;
const lineHunk = (lineIndex: number) => lines.value.slice(0, lineIndex).filter((line) => line.startsWith("@@")).length;
const firstHunk = computed(() => lines.value.findIndex((line) => line.startsWith("@@")));
const unifiedCode = (line: string, index: number) => {
  const inBody = firstHunk.value >= 0 && index > firstHunk.value && !line.startsWith("@@");
  if (!inBody) return html.value[index] ?? "";
  return `<b>${line.slice(0, 1).replace(" ", "&nbsp;")}</b>${html.value[index] ?? ""}`;
};
</script>

<template>
  <div v-if="split && canSplit" class="diff split" role="table" :aria-label="t('runs.splitDiff')">
    <template v-for="(row, index) in rows" :key="index">
      <div v-if="row.kind === 'hunk'" class="hunk">{{ row.left }}<button v-if="canDiscard" type="button" class="drop" @click="emit('discardHunk', hunkIndex(index))">{{ t("runs.discardHunkLower") }}</button></div>
      <div v-else-if="row.kind === 'meta'" class="meta">{{ row.left }}</div>
      <div v-else class="pair">
        <span class="side" :class="{ del: row.leftChanged }" v-html="side(row.leftLine, '')" />
        <span class="side" :class="{ add: row.rightChanged }" v-html="side(row.rightLine, '')" />
      </div>
    </template>
    <em v-if="truncated">{{ t("runs.diffTruncated") }}</em>
  </div>
  <pre v-else class="diff unified"><span v-for="(line, index) in lines" :key="index" :class="`d-${diffLineClass(line)}`"><span v-html="unifiedCode(line, index)" /><button v-if="canDiscard && line.startsWith('@@')" type="button" class="drop" @click="emit('discardHunk', lineHunk(index))">{{ t("runs.discardHunkLower") }}</button></span><em v-if="truncated">{{ t("runs.diffTruncated") }}</em></pre>
</template>

<style scoped>
.diff { max-height: 320px; margin: 2px 0 6px; overflow: auto; border: 1px solid var(--hairline); border-radius: var(--r-xs); background: var(--bg); font-family: var(--font-mono); font-size: 13px; line-height: 1.5; }
.unified { padding: 8px 10px; white-space: pre; }
.unified span { display: block; }
.d-add { color: var(--ok); background: var(--ok-wash); }
.d-del { color: var(--danger); background: var(--danger-wash); }
.d-hunk { color: var(--accent-soft); }
.split { display: grid; padding: 4px 0; }
.hunk, .meta { padding: 1px 10px; color: var(--accent-soft); white-space: pre; }
.meta { color: var(--text-faint); }
.pair { display: grid; grid-template-columns: 1fr 1fr; }
.side { min-width: 0; padding: 0 10px; overflow: hidden; color: var(--text-dim); text-overflow: ellipsis; white-space: pre; }
.side:first-child { border-right: 1px solid var(--hairline); }
.side.del { color: var(--danger); background: var(--danger-wash); }
.side.add { color: var(--ok); background: var(--ok-wash); }
b { font-weight: 400; opacity: .7; }
.drop { margin-left: 12px; padding: 0 6px; border: 1px solid var(--hairline-strong); border-radius: var(--r-xs); color: var(--text-dim); background: var(--surface-1); cursor: pointer; font: inherit; font-size: 13px; }
.drop:hover { border-color: var(--danger); color: var(--danger); }
em { padding: 4px 10px; color: var(--text-faint); }
</style>
