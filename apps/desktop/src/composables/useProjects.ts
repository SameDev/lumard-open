import { t } from "../i18n/index.js";
import type { NavKey } from "../lib/nav.js";
import { computed, reactive, ref } from "vue";
import { projectResumeSchema, type Project, type ProjectFile, type ProjectResume } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";
import { buildMissionTree, maxGroupDepth, maxGroupSegmentLength, parentGroupPath, movedGroupPath, pathDepth, projectGroupPaths, rebaseGroupPath, type MissionDragSource } from "../lib/missionTree.js";

const collapsedGroupsStorageKey = "lumard.missions.collapsedGroups";

function readCollapsedGroups(): string[] {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(collapsedGroupsStorageKey) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [];
  } catch { return []; }
}

function writeCollapsedGroups(paths: string[]) {
  try { window.localStorage.setItem(collapsedGroupsStorageKey, JSON.stringify(paths)); } catch { /* storage unavailable */ }
}

export function slugify(value: string): string {
  return value.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80);
}

export interface UseProjectsDeps {
  loadProjectSessions: (projectId: string) => Promise<void>;
  refreshSessionLists: () => Promise<void>;
  newConversation: (projectId?: string) => void | Promise<void>;
  setActiveNav: (nav: NavKey) => void;
}

export function useProjects(deps: UseProjectsDeps) {
  const projects = ref<Project[]>([]);
  const activeProjectId = ref("");
  const projectFiles = ref<ProjectFile[]>([]);
  const projectResume = ref<ProjectResume | null>(null);
  const projectResumeLoading = ref(false);
  const showProjectForm = ref(false);
  const projectError = ref("");
  const editingProjectId = ref("");
  const projectFilesToUpload = ref<File[]>([]);
  const projectForm = reactive({ name: "", slug: "", path: "", repositoryUrl: "", defaultBranch: "main", groupPath: "" });
  const collapsedGroups = ref<string[]>(readCollapsedGroups());

  const missionTree = computed(() => buildMissionTree(projects.value));
  const groupPathOptions = computed(() => projectGroupPaths(projects.value));

  function toggleGroup(path: string) {
    collapsedGroups.value = collapsedGroups.value.includes(path) ? collapsedGroups.value.filter((item) => item !== path) : [...collapsedGroups.value, path];
    writeCollapsedGroups(collapsedGroups.value);
  }

  async function patchGroupPath(projectId: string, groupPath: string) {
    await request<Project>(`/v1/projects/${projectId}`, { method: "PATCH", body: JSON.stringify({ groupPath }) });
  }

  async function moveMission(source: MissionDragSource, targetPath: string, newName?: string) {
    const targetLabel = targetPath || t("files.root");
    try {
      if (source.kind === "project") {
        const project = projects.value.find((item) => item.id === source.id);
        if (!project) return;
        if (pathDepth(targetPath) > maxGroupDepth) throw new Error(t("projects.depthLimit", { count: maxGroupDepth }));
        await patchGroupPath(project.id, targetPath);
        activity.value.push(t("projects.moved", { name: project.name, target: targetLabel }));
      } else {
        const nextPath = newName ? `${targetPath ? `${targetPath}/` : ""}${newName}` : movedGroupPath(source.path, targetPath);
        const affected = projects.value.filter((item) => item.groupPath === source.path || item.groupPath?.startsWith(`${source.path}/`));
        const moves = affected.map((item) => ({ id: item.id, groupPath: rebaseGroupPath(item.groupPath ?? "", source.path, nextPath) }));
        if (moves.some((move) => pathDepth(move.groupPath) > maxGroupDepth)) throw new Error(t("projects.depthLimit", { count: maxGroupDepth }));
        await Promise.all(moves.map((move) => patchGroupPath(move.id, move.groupPath)));
        activity.value.push(newName ? t("projects.folderRenamed", { path: source.path, target: nextPath }) : t("projects.folderMoved", { path: source.path, target: targetLabel, count: moves.length }));
      }
      await loadProjects();
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.moveFailed"));
      await loadProjects();
    }
  }

  const activeProject = computed(() => projects.value.find((project) => project.id === activeProjectId.value));

  async function loadProjects() {
    projects.value = await request<Project[]>("/v1/projects");
  }

  async function loadProjectFiles(projectId: string) {
    projectFiles.value = projectId ? await request<ProjectFile[]>(`/v1/projects/${projectId}/context-files`) : [];
  }

  async function loadProjectResume(projectId: string) {
    projectResume.value = null;
    projectResumeLoading.value = true;
    try {
      const snapshot = projectResumeSchema.parse(await request(`/v1/projects/${projectId}/resume`));
      if (activeProjectId.value === projectId) projectResume.value = snapshot;
    } catch (error: unknown) {
      if (activeProjectId.value === projectId) projectError.value = error instanceof Error ? error.message : t("projects.resumeFailed");
    } finally {
      if (activeProjectId.value === projectId) projectResumeLoading.value = false;
    }
  }

  function selectProject(projectId: string) {
    deps.setActiveNav("projects");
    activeProjectId.value = projectId;
    void deps.loadProjectSessions(projectId);
    void loadProjectFiles(projectId);
    void loadProjectResume(projectId);
  }

  function onProjectNameInput() {
    if (!projectForm.slug) projectForm.slug = slugify(projectForm.name);
  }

  async function uploadContextFile(projectId: string, file: File) {
    await request(`/v1/projects/${projectId}/context-files`, { method: "POST", body: JSON.stringify({ fileName: file.name, content: await file.text(), mimeType: file.type || undefined }) });
  }

  async function onContextFilesInput(event: Event) {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    if (showProjectForm.value || !activeProject.value) {
      projectFilesToUpload.value = files;
      return;
    }
    try {
      for (const file of files) await uploadContextFile(activeProject.value.id, file);
      await loadProjectFiles(activeProject.value.id);
      activity.value.push(t("projects.filesAdded", { count: files.length }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.filesFailed"));
    }
    input.value = "";
  }

  async function createProject() {
    projectError.value = "";
    try {
      const created = await request<Project>("/v1/projects", { method: "POST", body: JSON.stringify({ slug: projectForm.slug || slugify(projectForm.name), name: projectForm.name, path: projectForm.path, repositoryUrl: projectForm.repositoryUrl || undefined, defaultBranch: projectForm.defaultBranch || undefined, groupPath: projectForm.groupPath || undefined }) });
      for (const file of projectFilesToUpload.value) await uploadContextFile(created.id, file);
      await loadProjects();
      selectProject(created.id);
      showProjectForm.value = false;
      resetProjectForm();
      activity.value = [t("projects.created", { name: created.name })];
    } catch (error: unknown) {
      projectError.value = error instanceof Error ? error.message : t("projects.createFailed");
    }
  }

  function resetProjectForm() {
    projectForm.name = "";
    projectForm.slug = "";
    projectForm.path = "";
    projectForm.repositoryUrl = "";
    projectForm.defaultBranch = "main";
    projectForm.groupPath = "";
    projectFilesToUpload.value = [];
    projectError.value = "";
  }

  function openNewProject(groupPath = "") {
    editingProjectId.value = "";
    resetProjectForm();
    projectForm.groupPath = groupPath;
    showProjectForm.value = true;
  }

  function openEditProject(projectId?: string) {
    const project = projectId ? projects.value.find((item) => item.id === projectId) : activeProject.value;
    if (!project) return;
    editingProjectId.value = project.id;
    projectError.value = "";
    projectFilesToUpload.value = [];
    projectForm.name = project.name;
    projectForm.slug = project.slug;
    projectForm.path = project.path;
    projectForm.repositoryUrl = project.repositoryUrl ?? "";
    projectForm.defaultBranch = project.defaultBranch ?? "";
    projectForm.groupPath = project.groupPath ?? "";
    showProjectForm.value = true;
  }

  function closeProjectForm() {
    showProjectForm.value = false;
    editingProjectId.value = "";
  }

  async function updateProject() {
    projectError.value = "";
    try {
      await request<Project>(`/v1/projects/${editingProjectId.value}`, { method: "PATCH", body: JSON.stringify({ name: projectForm.name, path: projectForm.path, repositoryUrl: projectForm.repositoryUrl, defaultBranch: projectForm.defaultBranch, groupPath: projectForm.groupPath }) });
      await loadProjects();
      closeProjectForm();
      activity.value.push(t("projects.updated"));
    } catch (error: unknown) {
      projectError.value = error instanceof Error ? error.message : t("projects.updateFailed");
    }
  }

  async function submitProjectForm() {
    if (editingProjectId.value) await updateProject(); else await createProject();
  }

  async function deleteProject(projectId?: string) {
    const project = projectId ? projects.value.find((item) => item.id === projectId) : activeProject.value;
    if (!project) return;
    if (!(await confirmDialog({ title: t("projects.deleteTitle"), message: t("projects.deleteMessage", { name: project.name }), confirmLabel: t("common.delete"), danger: true }))) return;
    try {
      await request<void>(`/v1/projects/${project.id}`, { method: "DELETE" });
      if (activeProjectId.value === project.id) {
        activeProjectId.value = "";
        projectFiles.value = [];
        await deps.loadProjectSessions("");
      }
      await loadProjects();
      await deps.refreshSessionLists();
      activity.value.push(t("projects.deleted", { name: project.name }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.deleteFailed"));
    }
  }

  async function startProjectConversation(projectId?: string) {
    const id = projectId ?? activeProject.value?.id;
    if (id) await deps.newConversation(id);
  }

  async function renameProject(projectId: string, name: string) {
    const project = projects.value.find((item) => item.id === projectId);
    const nextName = name.trim();
    if (!project || !nextName || nextName === project.name) return;
    try {
      await request<Project>(`/v1/projects/${projectId}`, { method: "PATCH", body: JSON.stringify({ name: nextName }) });
      await loadProjects();
      activity.value.push(t("projects.renamed", { name: project.name, nextName }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.renameFailed"));
    }
  }

  async function renameGroup(path: string, name: string) {
    const nextName = name.trim();
    if (!nextName || nextName.includes("/") || nextName.length > maxGroupSegmentLength || nextName === path.slice(path.lastIndexOf("/") + 1)) return;
    await moveMission({ kind: "group", path }, parentGroupPath(path), nextName);
  }

  async function ungroupProject(projectId: string) {
    const project = projects.value.find((item) => item.id === projectId);
    if (!project) return;
    try {
      await patchGroupPath(projectId, "");
      await loadProjects();
      activity.value.push(t("projects.movedToRoot", { name: project.name }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.moveFailed"));
    }
  }

  async function ungroupFolder(path: string) {
    const parent = parentGroupPath(path);
    const affected = projects.value.filter((item) => item.groupPath === path || item.groupPath?.startsWith(`${path}/`));
    try {
      await Promise.all(affected.map((item) => patchGroupPath(item.id, item.groupPath === path ? parent : `${parent ? `${parent}/` : ""}${item.groupPath!.slice(path.length + 1)}`)));
      await loadProjects();
      activity.value.push(t("projects.folderDissolved", { path, count: affected.length }));
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("projects.dissolveFailed"));
      await loadProjects();
    }
  }

  return {
    projects,
    activeProjectId,
    projectFiles,
    projectResume,
    projectResumeLoading,
    showProjectForm,
    projectError,
    editingProjectId,
    projectFilesToUpload,
    projectForm,
    collapsedGroups,
    missionTree,
    groupPathOptions,
    toggleGroup,
    moveMission,
    renameProject,
    renameGroup,
    ungroupFolder,
    ungroupProject,
    activeProject,
    loadProjects,
    loadProjectFiles,
    loadProjectResume,
    selectProject,
    onProjectNameInput,
    onContextFilesInput,
    uploadContextFile,
    createProject,
    openNewProject,
    openEditProject,
    closeProjectForm,
    submitProjectForm,
    deleteProject,
    startProjectConversation
  };
}
