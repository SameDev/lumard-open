import { t, type MessageKey } from "../i18n/index.js";
import { reactive, ref } from "vue";
import type { Memory } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";

const categoryLabels: Record<Memory["category"], MessageKey> = {
  identity: "memories.identity",
  project: "memories.project",
  preference: "memories.preference",
  procedure: "memories.procedure",
  decision: "memories.decision",
  person: "memories.person",
  idea: "memories.idea",
  pending: "memories.pending",
  knowledge: "memories.knowledge"
};

export function categoryLabel(category: Memory["category"]): string {
  return t(categoryLabels[category]);
}

export interface UseMemoriesDeps {
  activeSessionId: () => string | undefined;
}

export function useMemories(deps: UseMemoriesDeps) {
  const memories = ref<Memory[]>([]);
  const memoryForm = reactive({ category: "identity" as Memory["category"], title: "", content: "" });
  const focusedMemoryId = ref<string | null>(null);
  const editingMemoryId = ref<string | null>(null);
  const editForm = reactive({ category: "identity" as Memory["category"], title: "", content: "" });

  async function loadMemories() {
    try {
      memories.value = await request<Memory[]>("/v1/memories");
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("memories.loadFailed");
    }
  }

  async function saveMemory(): Promise<boolean> {
    if (!memoryForm.title.trim() || !memoryForm.content.trim()) return false;
    try {
      const sourceSessionId = deps.activeSessionId();
      const created = await request<Memory>("/v1/memories", { method: "POST", body: JSON.stringify({ ...memoryForm, ...(sourceSessionId ? { sourceSessionId } : {}) }) });
      memories.value.unshift(created);
      memoryForm.title = "";
      memoryForm.content = "";
      return true;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("memories.saveFailed"));
      return false;
    }
  }

  async function deleteMemory(memory: Memory) {
    if (!(await confirmDialog({ title: t("memories.deleteTitle"), message: t("memories.deleteMessage", { title: memory.title }), confirmLabel: t("common.erase"), danger: true }))) return;
    try {
      await request<void>(`/v1/memories/${memory.id}`, { method: "DELETE" });
      memories.value = memories.value.filter((item) => item.id !== memory.id);
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("memories.deleteFailed"));
    }
  }

  function beginEdit(memory: Memory) {
    editingMemoryId.value = memory.id;
    editForm.category = memory.category;
    editForm.title = memory.title;
    editForm.content = memory.content;
  }

  function cancelEdit() {
    editingMemoryId.value = null;
  }

  async function updateMemory(): Promise<boolean> {
    const id = editingMemoryId.value;
    if (!id || !editForm.title.trim() || !editForm.content.trim()) return false;
    try {
      const updated = await request<Memory>(`/v1/memories/${id}`, { method: "PATCH", body: JSON.stringify(editForm) });
      memories.value = memories.value.map((item) => item.id === updated.id ? updated : item);
      editingMemoryId.value = null;
      return true;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("memories.updateFailed"));
      return false;
    }
  }

  return { memories, memoryForm, focusedMemoryId, editingMemoryId, editForm, loadMemories, saveMemory, deleteMemory, beginEdit, cancelEdit, updateMemory };
}
