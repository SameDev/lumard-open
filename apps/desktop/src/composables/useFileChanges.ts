import { t } from "../i18n/index.js";
import { ref } from "vue";
import { fileChangeSchema, type FileChange } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { confirmDialog } from "../lib/confirm.js";
import { useCoreEvents } from "./useCoreEvents.js";

const writeTools = new Set(["filesystem.write_file", "code.edit", "obsidian.write_note", "undo.apply"]);

export function useFileChanges() {
  const changes = ref<FileChange[]>([]);
  const error = ref("");
  const undoingId = ref<string | null>(null);
  let unsubscribe: (() => void) | undefined;

  async function load() {
    try {
      changes.value = fileChangeSchema.array().parse(await request("/v1/undo"));
    } catch {
      changes.value = [];
    }
  }

  async function undo(change: FileChange) {
    if (undoingId.value !== null) return;
    if (change.created && !(await confirmDialog({
      title: t("fileChanges.deleteTitle"),
      message: t("fileChanges.deleteMessage", { path: change.path }),
      confirmLabel: t("common.erase"),
      danger: true
    }))) return;
    undoingId.value = change.id;
    error.value = "";
    try {
      await request(`/v1/undo/${encodeURIComponent(change.id)}`, { method: "POST" });
    } catch (failure: unknown) {
      error.value = failure instanceof Error ? failure.message : t("fileChanges.undoFailed");
    } finally {
      undoingId.value = null;
    }
    await load();
  }

  function start() {
    void load();
    unsubscribe = useCoreEvents().on((event) => {
      if (event.type === "file.undone" || (event.type === "tool.completed" && writeTools.has(String(event.payload.tool ?? "")))) void load();
    });
  }

  function stop() {
    unsubscribe?.();
  }

  return { changes, error, undoingId, load, undo, start, stop };
}
