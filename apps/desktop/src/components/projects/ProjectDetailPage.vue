<script setup lang="ts">
import { t } from "../../i18n/index.js";
import { chatTitle } from "../../lib/chatTitle.js";
import type { Project, ProjectFile, ProjectResume, Session, Task } from "@lumard/contracts";
import { formatBytes } from "../../lib/format.js";
import ProjectReposSection from "./ProjectReposSection.vue";
import GitPanel from "./GitPanel.vue";

defineProps<{
  activeProject: Project | undefined;
  projectFiles: ProjectFile[];
  projectSessions: Session[];
  resume: ProjectResume | null;
  resumeLoading: boolean;
  projectHealth: {
    open: Task[];
    high: number;
    completed: number;
    total: number;
    tone: string;
    label: string;
  };
  sessionDate: (value: string) => string;
}>();

const emit = defineEmits<{
  startConversation: [];
  resumeConversation: [];
  edit: [];
  delete: [];
  contextFilesSelected: [event: Event];
  openSession: [session: Session];
  deleteSession: [session: Session];
  toggleTask: [task: Task];
}>();
</script>

<template>
  <div v-if="activeProject" class="project-detail">
    <div class="detail-heading">
      <div><h2>{{ activeProject.name }}</h2><p>{{ activeProject.path }}</p></div>
      <div class="detail-actions">
        <button class="panel-action" type="button" @click="emit('edit')"><i class="icon-[lucide--pencil]" /> {{ t("projects.edit") }}</button>
        <button class="panel-action danger-action" type="button" @click="emit('delete')"><i class="icon-[lucide--trash-2]" /> {{ t("common.delete") }}</button>
        <button class="panel-action primary-action" type="button" @click="emit('startConversation')"><i class="icon-[lucide--messages-square]" /> {{ t("chat.newChat") }}</button>
      </div>
    </div>
    <section class="detail-section project-resume" :aria-label="t('projects.resumeLabel')">
      <div class="detail-section-heading">
        <div><h3>{{ t("projects.resumeTitle") }}</h3><p>{{ t("projects.resumeIntro") }}</p></div>
        <button class="panel-action primary-action" type="button" @click="emit('resumeConversation')"><i class="icon-[lucide--messages-square]" /> {{ resume?.lastSession ? t("projects.continueChat") : t("projects.talkAbout") }}</button>
      </div>
      <p v-if="resumeLoading" class="empty-hint">{{ t("projects.resumeLoading") }}</p>
      <div v-else-if="resume" class="project-resume-grid">
        <div><small>{{ t("focus.nextStep") }}</small><p>{{ resume.nextStep ?? resume.openTasks[0]?.title ?? t("projects.noNextStep") }}</p><time v-if="resume.nextStepSource">{{ t("projects.nextStepFromFocus", { date: sessionDate(resume.nextStepSource.recordedAt) }) }}</time><time v-else-if="resume.openTasks[0]">{{ t("projects.nextStepFromTask", { date: sessionDate(resume.openTasks[0].updatedAt) }) }}</time></div>
        <div><small>{{ t("projects.lastChat") }}</small><p>{{ resume.lastSession?.summary || resume.lastSession?.title || t("projects.noChat") }}</p><time v-if="resume.lastSession">{{ sessionDate(resume.lastSession.updatedAt) }}</time></div>
        <div v-if="resume.lastDecision"><small>{{ t("projects.lastDecision") }}</small><p>{{ resume.lastDecision.title }}: {{ resume.lastDecision.content }}</p><time>{{ t("projects.decisionMeta", { basis: resume.lastDecision.basis === 'inferred' ? t("projects.decisionInferred") : t("projects.decisionRecorded"), date: sessionDate(resume.lastDecision.updatedAt) }) }}</time></div>
        <div v-if="resume.lastChange"><small>Git</small><p>{{ resume.lastChange.kind === 'project.commit_created' ? t("projects.newCommitSeen") : t("projects.localChangesSeen") }}</p><time>{{ sessionDate(resume.lastChange.at) }}</time></div>
      </div>
      <p v-else class="empty-hint">{{ t("projects.noResume") }}</p>
    </section>
    <section class="detail-section project-health-section">
      <div class="detail-section-heading">
        <div><h3>{{ t("projects.health") }}</h3><p>{{ t("projects.healthIntro") }}</p></div>
        <span :class="['project-health-status', projectHealth.tone]"><i class="icon-[lucide--heart-pulse]" /> {{ projectHealth.label }}</span>
      </div>
      <div class="project-health-metrics">
        <div class="project-health-metric"><strong>{{ projectHealth.open.length }}</strong><span>{{ t("tasks.openLower") }}</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.high }}</strong><span>{{ t("projects.highPriority") }}</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.completed }}</strong><span>{{ t("projects.completed") }}</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.total }}</strong><span>{{ t("projects.total") }}</span></div>
      </div>
      <div v-if="projectHealth.open.length" class="project-next-actions">
        <button v-for="task in projectHealth.open.slice(0, 5)" :key="task.id" class="project-task-row" type="button" @click="emit('toggleTask', task)">
          <i class="icon-[lucide--circle]" />
          <span>{{ task.title }}</span>
          <small v-if="task.priority === 'high'">{{ t("projects.high") }}</small>
        </button>
        <p v-if="projectHealth.open.length > 5" class="empty-hint">{{ t("projects.moreTasks", { count: projectHealth.open.length - 5 }) }}</p>
      </div>
      <p v-else class="empty-hint">{{ t("projects.noTasks") }}</p>
    </section>
    <ProjectReposSection :project-id="activeProject.id" :project-path="activeProject.path" />
    <GitPanel :project-id="activeProject.id" />
    <section class="detail-section">
      <div class="detail-section-heading">
        <div><h3>{{ t("projects.contextFiles") }}</h3><p>{{ t("projects.contextFilesIntro") }}</p></div>
        <label class="panel-action upload-action">
          <i class="icon-[lucide--upload]" /> {{ t("projects.addFiles") }}
          <input type="file" multiple accept=".md,.txt,.json,.ts,.tsx,.js,.jsx,.py,.yml,.yaml,.csv" @change="emit('contextFilesSelected', $event)" />
        </label>
      </div>
      <div v-if="projectFiles.length" class="file-list">
        <div v-for="file in projectFiles" :key="file.id" class="file-row"><i class="icon-[lucide--file-text]" /><span>{{ file.fileName }}</span><small>{{ formatBytes(file.sizeBytes) }}</small></div>
      </div>
      <p v-else class="empty-hint">{{ t("projects.noContextFiles") }}</p>
    </section>
    <section class="detail-section">
      <div class="detail-section-heading"><div><h3>{{ t("projects.chats") }}</h3><p>{{ t("projects.chatsIntro") }}</p></div></div>
      <div v-if="projectSessions.length" class="project-session-list">
        <div v-for="item in projectSessions" :key="item.id" class="history-row">
          <button type="button" class="history-item" @click="emit('openSession', item)">
            <span class="history-icon"><i class="icon-[lucide--message-square]" /></span>
            <span><strong>{{ chatTitle(item.title) }}</strong><small>{{ item.summary ?? t("projects.noSummary") }}</small></span>
            <time>{{ sessionDate(item.startedAt) }}</time>
          </button>
          <button type="button" class="history-item-delete" :aria-label="t('chat.deleteNamed', { title: chatTitle(item.title) })" :title="t('chat.deleteChat')" @click="emit('deleteSession', item)"><i class="icon-[lucide--trash-2]" /></button>
        </div>
      </div>
      <p v-else class="empty-hint">{{ t("projects.noChats") }}</p>
    </section>
  </div>
  <div v-else class="project-detail empty-detail">
    <i class="icon-[lucide--folder-plus]" />
    <h2>{{ t("projects.selectTitle") }}</h2>
    <p>{{ t("projects.selectHint") }}</p>
  </div>
</template>
