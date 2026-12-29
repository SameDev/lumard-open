<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, ref, watch } from "vue";
import { gitPreviewSchema, gitTreeSchema, type GitPreview, type GitTreeEntry } from "@lumard/contracts";
import { request } from "../../lib/api.js";

const props = defineProps<{ projectId: string; repo: string }>();
const entries = ref<GitTreeEntry[]>([]);
const currentPath = ref("");
const preview = ref<GitPreview | null>(null);
const selectedPath = ref("");
const error = ref("");
const loading = ref(false);
const truncated = ref(false);
let requestId = 0;
const crumbs = computed(() => currentPath.value ? currentPath.value.split("/") : []);

function base() { return `/v1/projects/${encodeURIComponent(props.projectId)}/git`; }
function query(path?: string) {
  const params = new URLSearchParams();
  if (props.repo) params.set("repo", props.repo);
  if (path) params.set("path", path);
  return params.toString();
}

async function loadDirectory(path = "") {
  const sequence = ++requestId;
  loading.value = true;
  error.value = "";
  try {
    const result = gitTreeSchema.parse(await request<unknown>(`${base()}/tree?${query(path)}`));
    if (sequence !== requestId) return;
    currentPath.value = result.path;
    entries.value = result.entries;
    truncated.value = result.truncated;
    selectedPath.value = "";
    preview.value = null;
  } catch (cause) {
    if (sequence === requestId) error.value = cause instanceof Error ? cause.message : t("files.listFailed");
  } finally {
    if (sequence === requestId) loading.value = false;
  }
}

async function openEntry(entry: GitTreeEntry) {
  if (entry.kind === "directory") return loadDirectory(entry.path);
  if (entry.kind !== "file") return;
  const sequence = ++requestId;
  selectedPath.value = entry.path;
  preview.value = null;
  error.value = "";
  try {
    const result = gitPreviewSchema.parse(await request<unknown>(`${base()}/preview?${query(entry.path)}`));
    if (sequence === requestId) preview.value = result;
  } catch (cause) {
    if (sequence === requestId) error.value = cause instanceof Error ? cause.message : t("files.previewFailed");
  }
}

function goUp() {
  const parts = currentPath.value.split("/").filter(Boolean);
  parts.pop();
  void loadDirectory(parts.join("/"));
}

watch(() => [props.projectId, props.repo], () => void loadDirectory(""), { immediate: true });
</script>

<template>
  <div class="file-tree">
    <div class="file-tree-list">
      <div class="file-tree-crumbs">
        <button type="button" :disabled="!currentPath || loading" @click="loadDirectory('')">{{ t("files.root") }}</button>
        <template v-for="(crumb, index) in crumbs" :key="`${crumb}-${index}`">
          <span>/</span><button type="button" :disabled="loading" @click="loadDirectory(crumbs.slice(0, index + 1).join('/'))">{{ crumb }}</button>
        </template>
        <button v-if="currentPath" type="button" class="file-tree-up" :disabled="loading" :aria-label="t('files.parent')" @click="goUp"><i class="icon-[lucide--arrow-up]" /></button>
      </div>
      <p v-if="loading" class="empty-hint">{{ t("files.loading") }}</p>
      <button v-for="entry in entries" :key="entry.path" type="button" class="file-tree-entry" :class="{ selected: selectedPath === entry.path }" :disabled="entry.kind === 'link' || loading" @click="openEntry(entry)">
        <i :class="entry.kind === 'directory' ? 'icon-[lucide--folder]' : entry.kind === 'link' ? 'icon-[lucide--link]' : 'icon-[lucide--file-text]'" />
        <span class="file-tree-name">{{ entry.name }}</span>
        <span v-if="entry.status !== 'clean'" class="file-tree-status" :class="entry.status">{{ entry.status === 'modified' ? 'M' : entry.status === 'new' ? 'U' : 'I' }}</span>
      </button>
      <p v-if="!loading && !entries.length && !error" class="empty-hint">{{ t("files.empty") }}</p>
      <p v-if="truncated" class="empty-hint">{{ t("files.limit") }}</p>
    </div>
    <div class="file-tree-preview">
      <p v-if="error" class="form-error">{{ error }}</p>
      <template v-else-if="preview">
        <div class="file-tree-preview-heading"><strong>{{ preview.path }}</strong><small v-if="preview.truncated">{{ t("files.previewLimit") }}</small></div>
        <pre>{{ preview.content }}</pre>
      </template>
      <p v-else class="empty-hint">{{ t("files.pick") }}</p>
    </div>
  </div>
</template>

<style scoped>
.file-tree { display: grid; grid-template-columns: minmax(220px, 0.7fr) minmax(0, 1.3fr); min-height: 260px; border: 1px solid var(--hairline); border-radius: var(--r-sm); overflow: hidden; }
.file-tree-list { max-height: 520px; overflow: auto; border-right: 1px solid var(--hairline); }
.file-tree-crumbs { position: sticky; top: 0; display: flex; align-items: center; gap: 4px; min-height: 34px; padding: 4px 8px; color: var(--text-faint); background: var(--surface-1); font-size: 13px; }
.file-tree-crumbs button { max-width: 120px; overflow: hidden; border: 0; color: var(--text-dim); background: transparent; cursor: pointer; font: inherit; text-overflow: ellipsis; white-space: nowrap; }
.file-tree-crumbs button:disabled { cursor: default; }
.file-tree-crumbs .file-tree-up { margin-left: auto; }
.file-tree-entry { display: flex; align-items: center; gap: 8px; width: 100%; padding: 5px 10px; border: 0; color: var(--text); background: transparent; cursor: pointer; font: inherit; text-align: left; }
.file-tree-entry:hover, .file-tree-entry.selected { background: var(--surface-1); }
.file-tree-entry:disabled { cursor: default; opacity: .65; }
.file-tree-name { min-width: 0; overflow: hidden; font-family: var(--font-mono); font-size: 14px; text-overflow: ellipsis; white-space: nowrap; }
.file-tree-status { margin-left: auto; color: var(--text-faint); font: 13px var(--font-mono); }
.file-tree-status.modified { color: var(--warn); }
.file-tree-status.new { color: var(--accent-soft); }
.file-tree-status.ignored { color: var(--text-faint); }
.file-tree-preview { min-width: 0; max-height: 560px; overflow: auto; }
.file-tree-preview-heading { display: flex; justify-content: space-between; gap: 12px; padding: 8px 10px; border-bottom: 1px solid var(--hairline); font: 13px var(--font-mono); }
.file-tree-preview-heading small { color: var(--text-faint); font-family: var(--font-sans); }
.file-tree-preview pre { margin: 0; padding: 10px; overflow: auto; color: var(--text); font: 13px/1.5 var(--font-mono); white-space: pre; }
@media (max-width: 760px) { .file-tree { grid-template-columns: minmax(0, 1fr); } .file-tree-list { max-height: 260px; border-right: 0; border-bottom: 1px solid var(--hairline); } }
</style>
