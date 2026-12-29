<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import type { Project } from "@lumard/contracts";
import { missionCode } from "../../lib/format.js";
import { missionDrag } from "../../lib/missionDrag.js";
import { missionKey, missionRenaming, openMissionMenu, type MissionMenuTarget } from "../../lib/missionMenu.js";
import { canDropOn, countProjects, type MissionDragSource, type MissionGroup } from "../../lib/missionTree.js";

const props = defineProps<{
  groups: MissionGroup[];
  projects: Project[];
  activeProjectId: string;
  collapsedPaths: string[];
  depth: number;
}>();

const emit = defineEmits<{ select: [projectId: string]; toggle: [path: string]; move: [source: MissionDragSource, targetPath: string]; renameProject: [projectId: string, name: string]; renameGroup: [path: string, name: string] }>();

const hoverPath = ref<string | null>(null);
let expandTimer: ReturnType<typeof setTimeout> | undefined;

const rootDropAllowed = computed(() => props.depth === 0 && missionDrag.value !== null && canDropOn(missionDrag.value, ""));

function startDrag(event: DragEvent, source: MissionDragSource) {
  event.dataTransfer?.setData("text/plain", source.kind === "project" ? source.id : source.path);
  if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
  missionDrag.value = source;
}

function endDrag() {
  missionDrag.value = null;
  clearHover();
}

function clearHover() {
  hoverPath.value = null;
  clearTimeout(expandTimer);
}

function isValidTarget(path: string): boolean {
  return missionDrag.value !== null && canDropOn(missionDrag.value, path);
}

function overTarget(event: DragEvent, path: string, collapsed: boolean) {
  if (!isValidTarget(path)) return;
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
  if (hoverPath.value === path) return;
  hoverPath.value = path;
  clearTimeout(expandTimer);
  if (collapsed && path) expandTimer = setTimeout(() => emit("toggle", path), 700);
}

function leaveTarget(path: string) {
  if (hoverPath.value === path) clearHover();
}

function dropOn(event: DragEvent, path: string) {
  event.preventDefault();
  const source = missionDrag.value;
  endDrag();
  if (source && canDropOn(source, path)) emit("move", source, path);
}

function describeDrag(): string {
  const source = missionDrag.value;
  if (!source) return "";
  if (source.kind === "project") return t("projects.moving", { name: props.projects.find((item) => item.id === source.id)?.name ?? t("projects.projectLower") });
  return t("projects.movingFolder", { path: source.path });
}

const renameInput = ref<HTMLInputElement[] | HTMLInputElement | null>(null);
const renameDraft = ref("");

function isRenaming(target: MissionMenuTarget): boolean {
  return missionRenaming.value === missionKey(target);
}

function showMenu(event: MouseEvent, target: MissionMenuTarget) {
  event.preventDefault();
  event.stopPropagation();
  openMissionMenu(event.clientX, event.clientY, target);
}

function showMenuFromButton(event: MouseEvent, target: MissionMenuTarget) {
  event.stopPropagation();
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  openMissionMenu(rect.left, rect.bottom + 4, target);
}

watch(missionRenaming, async (key) => {
  if (!key) return;
  const group = props.groups.find((item) => missionKey({ kind: "group", path: item.path }) === key);
  const project = props.projects.find((item) => missionKey({ kind: "project", id: item.id }) === key);
  if (!group && !project) return;
  renameDraft.value = group ? group.name : project?.name ?? "";
  await nextTick();
  const input = Array.isArray(renameInput.value) ? renameInput.value[0] : renameInput.value;
  input?.focus();
  input?.select();
});

function commitRename(target: MissionMenuTarget) {
  if (!isRenaming(target)) return;
  missionRenaming.value = null;
  if (target.kind === "project") emit("renameProject", target.id, renameDraft.value);
  else emit("renameGroup", target.path, renameDraft.value);
}

function cancelRename() {
  missionRenaming.value = null;
}

onBeforeUnmount(() => clearTimeout(expandTimer));
</script>

<template>
  <div v-for="group in groups" :key="group.path" :class="['mission-group', { dragging: missionDrag?.kind === 'group' && missionDrag.path === group.path }]">
    <div class="mission-row">
      <input
        v-if="isRenaming({ kind: 'group', path: group.path })"
        ref="renameInput"
        v-model="renameDraft"
        class="mission-rename"
        :style="{ marginLeft: `${10 + depth * 14}px` }"
        maxlength="40"
        :aria-label="t('projects.newFolderName')"
        @keydown.enter.prevent="commitRename({ kind: 'group', path: group.path })"
        @keydown.esc.prevent="cancelRename"
        @blur="commitRename({ kind: 'group', path: group.path })"
      />
      <button
        v-else
        type="button"
        :class="['mission-folder', { 'drop-target': hoverPath === group.path, 'drop-blocked': missionDrag && !isValidTarget(group.path) }]"
        :style="{ paddingLeft: `${10 + depth * 14}px` }"
        :aria-expanded="!collapsedPaths.includes(group.path)"
        draggable="true"
        :title="t('projects.folderHint')"
        @click="emit('toggle', group.path)"
        @contextmenu="showMenu($event, { kind: 'group', path: group.path })"
        @dragstart="startDrag($event, { kind: 'group', path: group.path })"
        @dragend="endDrag"
        @dragover="overTarget($event, group.path, collapsedPaths.includes(group.path))"
        @dragleave="leaveTarget(group.path)"
        @drop="dropOn($event, group.path)"
      >
        <i :class="[collapsedPaths.includes(group.path) ? 'icon-[lucide--chevron-right]' : 'icon-[lucide--chevron-down]']" aria-hidden="true" />
        <i :class="[hoverPath === group.path ? 'icon-[lucide--folder-open]' : 'icon-[lucide--folder]']" aria-hidden="true" />
        <span>{{ group.name }}</span>
        <small>{{ countProjects(group) }}</small>
      </button>
      <button type="button" class="mission-more" :aria-label="t('projects.folderOptions')" :title="t('projects.options')" @click="showMenuFromButton($event, { kind: 'group', path: group.path })"><i class="icon-[lucide--ellipsis]" /></button>
    </div>
    <MissionTree v-if="!collapsedPaths.includes(group.path)" :groups="group.groups" :projects="group.projects" :active-project-id="activeProjectId" :collapsed-paths="collapsedPaths" :depth="depth + 1" @select="emit('select', $event)" @toggle="emit('toggle', $event)" @move="(source, target) => emit('move', source, target)" @rename-project="(id, name) => emit('renameProject', id, name)" @rename-group="(path, name) => emit('renameGroup', path, name)" />
  </div>
  <div v-for="project in projects" :key="project.id" class="mission-row">
    <input
      v-if="isRenaming({ kind: 'project', id: project.id })"
      ref="renameInput"
      v-model="renameDraft"
      class="mission-rename"
      :style="{ marginLeft: `${10 + depth * 14}px` }"
      maxlength="120"
      :aria-label="t('projects.newProjectName')"
      @keydown.enter.prevent="commitRename({ kind: 'project', id: project.id })"
      @keydown.esc.prevent="cancelRename"
      @blur="commitRename({ kind: 'project', id: project.id })"
    />
    <button
      v-else
      type="button"
      :class="['mission-item', { active: activeProjectId === project.id, dragging: missionDrag?.kind === 'project' && missionDrag.id === project.id }]"
      :style="{ paddingLeft: `${10 + depth * 14}px` }"
      :title="t('projects.projectHint', { name: project.name })"
      draggable="true"
      @click="emit('select', project.id)"
      @contextmenu="showMenu($event, { kind: 'project', id: project.id })"
      @dragstart="startDrag($event, { kind: 'project', id: project.id, groupPath: project.groupPath ?? '' })"
      @dragend="endDrag"
    ><code>{{ missionCode(project.name) }}</code><span>{{ project.name }}</span></button>
    <button type="button" class="mission-more" :aria-label="t('projects.projectOptions')" :title="t('projects.options')" @click="showMenuFromButton($event, { kind: 'project', id: project.id })"><i class="icon-[lucide--ellipsis]" /></button>
  </div>
  <div
    v-if="depth === 0 && missionDrag"
    :class="['mission-drop-root', { 'drop-target': hoverPath === '', disabled: !rootDropAllowed }]"
    @dragover="overTarget($event, '', false)"
    @dragleave="leaveTarget('')"
    @drop="dropOn($event, '')"
  >
    <strong>{{ describeDrag() }}</strong>
    <span>{{ rootDropAllowed ? t("projects.dropRootHint") : t("projects.dropHint") }}</span>
  </div>
</template>
