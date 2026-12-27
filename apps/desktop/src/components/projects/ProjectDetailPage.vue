<script setup lang="ts">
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
        <button class="panel-action" type="button" @click="emit('edit')"><i class="fa-solid fa-pen" /> Editar</button>
        <button class="panel-action danger-action" type="button" @click="emit('delete')"><i class="fa-solid fa-trash" /> Excluir</button>
        <button class="panel-action primary-action" type="button" @click="emit('startConversation')"><i class="fa-solid fa-comments" /> Nova conversa</button>
      </div>
    </div>
    <section class="detail-section project-resume" aria-label="Retomar projeto">
      <div class="detail-section-heading">
        <div><h3><i class="fa-solid fa-arrow-rotate-left h-icon" aria-hidden="true" />Retomar de onde parou</h3><p>Contexto registrado neste projeto, sem adivinhar o que aconteceu fora dele.</p></div>
        <button class="panel-action primary-action" type="button" @click="emit('resumeConversation')"><i class="fa-solid fa-comments" /> {{ resume?.lastSession ? 'Continuar conversa' : 'Conversar sobre o projeto' }}</button>
      </div>
      <p v-if="resumeLoading" class="empty-hint">Buscando o último contexto…</p>
      <div v-else-if="resume" class="project-resume-grid">
        <div><small>Próximo passo</small><p>{{ resume.nextStep ?? resume.openTasks[0]?.title ?? 'Nenhum próximo passo registrado.' }}</p><time v-if="resume.nextStepSource">Registrado no foco em {{ sessionDate(resume.nextStepSource.recordedAt) }}</time><time v-else-if="resume.openTasks[0]">Tarefa aberta, atualizada em {{ sessionDate(resume.openTasks[0].updatedAt) }}</time></div>
        <div><small>Última conversa</small><p>{{ resume.lastSession?.summary || resume.lastSession?.title || 'Nenhuma conversa neste projeto.' }}</p><time v-if="resume.lastSession">{{ sessionDate(resume.lastSession.updatedAt) }}</time></div>
        <div v-if="resume.lastDecision"><small>Última decisão registrada</small><p>{{ resume.lastDecision.title }}: {{ resume.lastDecision.content }}</p><time>Memória {{ resume.lastDecision.basis === 'inferred' ? 'inferida e aprovada' : 'registrada' }} em {{ sessionDate(resume.lastDecision.updatedAt) }}</time></div>
        <div v-if="resume.lastChange"><small>Git</small><p>{{ resume.lastChange.kind === 'project.commit_created' ? 'Novo commit observado' : 'Alterações locais observadas' }}</p><time>{{ sessionDate(resume.lastChange.at) }}</time></div>
      </div>
      <p v-else class="empty-hint">Ainda não há contexto para retomar.</p>
    </section>
    <section class="detail-section project-health-section">
      <div class="detail-section-heading">
        <div><h3><i class="fa-solid fa-heart-pulse h-icon" aria-hidden="true" />Saúde do projeto</h3><p>Indicadores locais calculados a partir das tarefas deste projeto.</p></div>
        <span :class="['project-health-status', projectHealth.tone]"><i class="fa-solid fa-heart-pulse" /> {{ projectHealth.label }}</span>
      </div>
      <div class="project-health-metrics">
        <div class="project-health-metric"><strong>{{ projectHealth.open.length }}</strong><span>em aberto</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.high }}</strong><span>alta prioridade</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.completed }}</strong><span>concluídas</span></div>
        <div class="project-health-metric"><strong>{{ projectHealth.total }}</strong><span>total</span></div>
      </div>
      <div v-if="projectHealth.open.length" class="project-next-actions">
        <button v-for="task in projectHealth.open.slice(0, 5)" :key="task.id" class="project-task-row" type="button" @click="emit('toggleTask', task)">
          <i class="fa-regular fa-circle" />
          <span>{{ task.title }}</span>
          <small v-if="task.priority === 'high'">alta</small>
        </button>
        <p v-if="projectHealth.open.length > 5" class="empty-hint">+ {{ projectHealth.open.length - 5 }} tarefa(s) em aberto</p>
      </div>
      <p v-else class="empty-hint">Nenhuma pendência local neste projeto.</p>
    </section>
    <ProjectReposSection :project-id="activeProject.id" :project-path="activeProject.path" />
    <GitPanel :project-id="activeProject.id" />
    <section class="detail-section">
      <div class="detail-section-heading">
        <div><h3><i class="fa-solid fa-folder-open h-icon" aria-hidden="true" />Arquivos de contexto</h3><p>Textos enviados ao contexto do projeto, fora do repositório.</p></div>
        <label class="panel-action upload-action">
          <i class="fa-solid fa-arrow-up-from-bracket" /> Adicionar arquivos
          <input type="file" multiple accept=".md,.txt,.json,.ts,.tsx,.js,.jsx,.py,.yml,.yaml,.csv" @change="emit('contextFilesSelected', $event)" />
        </label>
      </div>
      <div v-if="projectFiles.length" class="file-list">
        <div v-for="file in projectFiles" :key="file.id" class="file-row"><i class="fa-solid fa-file-lines" /><span>{{ file.fileName }}</span><small>{{ formatBytes(file.sizeBytes) }}</small></div>
      </div>
      <p v-else class="empty-hint">Nenhum arquivo de contexto adicionado.</p>
    </section>
    <section class="detail-section">
      <div class="detail-section-heading"><div><h3><i class="fa-solid fa-comments h-icon" aria-hidden="true" />Conversas do projeto</h3><p>Histórico separado das conversas gerais.</p></div></div>
      <div v-if="projectSessions.length" class="project-session-list">
        <div v-for="item in projectSessions" :key="item.id" class="history-row">
          <button type="button" class="history-item" @click="emit('openSession', item)">
            <span class="history-icon"><i class="fa-solid fa-message" /></span>
            <span><strong>{{ item.title }}</strong><small>{{ item.summary ?? 'Sem resumo ainda' }}</small></span>
            <time>{{ sessionDate(item.startedAt) }}</time>
          </button>
          <button type="button" class="history-item-delete" :aria-label="`Excluir ${item.title}`" title="Excluir conversa" @click="emit('deleteSession', item)"><i class="fa-solid fa-trash" /></button>
        </div>
      </div>
      <p v-else class="empty-hint">Este projeto ainda não tem conversas.</p>
    </section>
  </div>
  <div v-else class="project-detail empty-detail">
    <i class="fa-solid fa-folder-plus" />
    <h2>Selecione um projeto</h2>
    <p>Escolha um projeto na barra lateral ou crie o primeiro para ver seus arquivos e conversas.</p>
  </div>
</template>
