<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, onBeforeUnmount, onMounted, ref, watch, nextTick } from "vue";
import type { Project } from "@lumard/contracts";
import { closeMissionMenu, missionKey, missionMenu, missionRenaming } from "../../lib/missionMenu.js";

const props = defineProps<{ projects: Project[]; collapsedPaths: string[] }>();

const emit = defineEmits<{
  open: [projectId: string];
  conversation: [projectId: string];
  edit: [projectId: string];
  delete: [projectId: string];
  ungroupProject: [projectId: string];
  newInGroup: [path: string];
  toggleGroup: [path: string];
  ungroupFolder: [path: string];
}>();

const menuElement = ref<HTMLElement | null>(null);
const position = ref({ x: 0, y: 0 });

const project = computed(() => {
  const target = missionMenu.value?.target;
  return target?.kind === "project" ? props.projects.find((item) => item.id === target.id) : undefined;
});

const groupPath = computed(() => {
  const target = missionMenu.value?.target;
  return target?.kind === "group" ? target.path : undefined;
});

watch(missionMenu, async (value) => {
  if (!value) return;
  position.value = { x: value.x, y: value.y };
  await nextTick();
  const rect = menuElement.value?.getBoundingClientRect();
  if (!rect) return;
  position.value = { x: Math.max(8, Math.min(value.x, window.innerWidth - rect.width - 8)), y: Math.max(8, Math.min(value.y, window.innerHeight - rect.height - 8)) };
});

function run(action: () => void) {
  action();
  closeMissionMenu();
}

function rename() {
  const target = missionMenu.value?.target;
  closeMissionMenu();
  if (target) missionRenaming.value = missionKey(target);
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") closeMissionMenu();
}

function onPointerDown(event: PointerEvent) {
  if (missionMenu.value && !menuElement.value?.contains(event.target as Node)) closeMissionMenu();
}

onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("pointerdown", onPointerDown, true);
  window.addEventListener("blur", closeMissionMenu);
  window.addEventListener("resize", closeMissionMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("pointerdown", onPointerDown, true);
  window.removeEventListener("blur", closeMissionMenu);
  window.removeEventListener("resize", closeMissionMenu);
});
</script>

<template>
  <Teleport to="body">
    <div v-if="missionMenu" ref="menuElement" class="mission-menu" role="menu" :style="{ left: `${position.x}px`, top: `${position.y}px` }" @contextmenu.prevent>
      <template v-if="project">
        <button type="button" role="menuitem" @click="run(() => emit('open', project!.id))"><i class="icon-[lucide--folder-open]" />{{ t("common.open") }}</button>
        <button type="button" role="menuitem" @click="run(() => emit('conversation', project!.id))"><i class="icon-[lucide--messages-square]" />{{ t("chat.newChat") }}</button>
        <hr />
        <button type="button" role="menuitem" @click="rename"><i class="icon-[lucide--text-cursor-input]" />{{ t("projects.rename") }}</button>
        <button type="button" role="menuitem" @click="run(() => emit('edit', project!.id))"><i class="icon-[lucide--pencil]" />{{ t("projects.editDetails") }}</button>
        <button v-if="project.groupPath" type="button" role="menuitem" @click="run(() => emit('ungroupProject', project!.id))"><i class="icon-[lucide--upload]" />{{ t("projects.moveToRoot") }}</button>
        <hr />
        <button type="button" role="menuitem" class="danger" @click="run(() => emit('delete', project!.id))"><i class="icon-[lucide--trash-2]" />{{ t("common.delete") }}</button>
      </template>
      <template v-else-if="groupPath">
        <button type="button" role="menuitem" @click="run(() => emit('toggleGroup', groupPath!))"><i :class="[collapsedPaths.includes(groupPath) ? 'icon-[lucide--chevron-down]' : 'icon-[lucide--chevron-up]']" />{{ collapsedPaths.includes(groupPath) ? t("common.expand") : t("common.collapse") }}</button>
        <button type="button" role="menuitem" @click="run(() => emit('newInGroup', groupPath!))"><i class="icon-[lucide--folder-plus]" />{{ t("projects.newHere") }}</button>
        <hr />
        <button type="button" role="menuitem" @click="rename"><i class="icon-[lucide--text-cursor-input]" />{{ t("projects.renameFolder") }}</button>
        <button type="button" role="menuitem" class="danger" @click="run(() => emit('ungroupFolder', groupPath!))"><i class="icon-[lucide--package-open]" />{{ t("projects.dissolveFolder") }}<small>{{ t("projects.dissolveHint") }}</small></button>
      </template>
    </div>
  </Teleport>
</template>
