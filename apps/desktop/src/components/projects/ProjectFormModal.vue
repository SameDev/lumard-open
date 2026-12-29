<script setup lang="ts">
import { t } from "../../i18n/index.js";
defineProps<{
  open: boolean;
  projectForm: { name: string; slug: string; path: string; repositoryUrl: string; defaultBranch: string; groupPath: string };
  projectFilesToUpload: File[];
  projectError: string;
  editing: boolean;
  groupOptions: string[];
}>();

const emit = defineEmits<{ close: []; submit: []; nameInput: []; contextFilesSelected: [event: Event] }>();
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <form class="project-modal" @submit.prevent="emit('submit')">
      <div class="modal-heading">
        <div><h2>{{ editing ? t("projects.formEdit") : t("projects.formCreate") }}</h2><p>{{ t("projects.formIntro") }}</p></div>
        <button class="icon-button" type="button" :aria-label="t('common.close')" @click="emit('close')"><i class="icon-[lucide--x]" /></button>
      </div>
      <label>{{ t("projects.name") }}<input v-model="projectForm.name" required :placeholder="t('projects.namePlaceholder')" @input="emit('nameInput')" /></label>
      <label v-if="!editing">Slug<input v-model="projectForm.slug" required :placeholder="t('projects.exampleSlug')" /></label>
      <label>{{ t("projects.group") }} <small>{{ t("projects.groupHint") }}</small><input v-model="projectForm.groupPath" list="projectGroupOptions" :placeholder="t('projects.groupPlaceholder')" /><datalist id="projectGroupOptions"><option v-for="option in groupOptions" :key="option" :value="option" /></datalist></label>
      <label>{{ t("projects.directory") }}<input v-model="projectForm.path" required :placeholder="t('projects.examplePath')" /></label>
      <label>{{ t("projects.githubRepo") }} <small>{{ t("common.optional") }}</small><input v-model="projectForm.repositoryUrl" placeholder="https://github.com/example/lumard" /></label>
      <label>{{ t("projects.defaultBranch") }}<input v-model="projectForm.defaultBranch" placeholder="main" /></label>
      <label v-if="!editing" class="file-picker">
        <span>{{ t("projects.contextFiles") }} <small>{{ t("projects.contextFilesLimit") }}</small></span>
        <input type="file" multiple accept=".md,.txt,.json,.ts,.tsx,.js,.jsx,.py,.yml,.yaml,.csv" @change="emit('contextFilesSelected', $event)" />
        <span class="file-picker-value">{{ projectFilesToUpload.length ? t("projects.filesSelected", { count: projectFilesToUpload.length }) : t("projects.selectFiles") }}</span>
      </label>
      <p v-if="projectError" class="form-error">{{ projectError }}</p>
      <div class="modal-actions">
        <button class="panel-action" type="button" @click="emit('close')">{{ t("common.cancel") }}</button>
        <button class="panel-action primary-action" type="submit"><i class="icon-[lucide--folder-plus]" /> {{ editing ? t("common.save") : t("projects.create") }}</button>
      </div>
    </form>
  </div>
</template>
