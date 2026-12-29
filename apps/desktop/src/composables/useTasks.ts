import { intlLocale, t } from "../i18n/index.js";
import { computed, reactive, ref, type Ref } from "vue";
import type { Project, Task } from "@lumard/contracts";
import { request } from "../lib/api.js";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { confirmDialog } from "../lib/confirm.js";

function formatTaskDate(value: Date): string {
  return new Intl.DateTimeFormat(intlLocale.value, { day: "2-digit", month: "short" }).format(value).replace(".", "");
}

export type TaskBoardColumn = { key: string; label: string; icon: string; tone: string; tasks: Task[] };

export interface UseTasksDeps {
  projects: Ref<Project[]>;
}

export function useTasks(deps: UseTasksDeps) {
  const tasks = ref<Task[]>([]);
  const taskForm = reactive({ title: "", details: "", priority: "normal" as Task["priority"], projectId: "" });
  const taskView = ref<"list" | "board">("list");
  const taskSprintFilter = ref<"all" | "current" | "backlog">("all");
  const taskBoardGroup = ref<"status" | "priority">("status");
  const taskFilter = ref<"open" | "completed" | "all">("open");
  const taskSearch = ref("");
  const focusedTaskId = ref<string | null>(null);
  const taskFilters = [{ value: "open", label: "tasks.filterOpen" }, { value: "completed", label: "tasks.filterCompleted" }, { value: "all", label: "tasks.filterAll" }] as const;

  const taskSearchTerm = computed(() => taskSearch.value.trim().toLocaleLowerCase("pt-BR"));
  const taskSprint = computed(() => {
    const today = new Date();
    const day = today.getDay();
    const mondayOffset = day === 0 ? -6 : 1 - day;
    const start = new Date(today);
    start.setDate(today.getDate() + mondayOffset);
    start.setHours(0, 0, 0, 0);
    const end = new Date(start);
    end.setDate(start.getDate() + 6);
    end.setHours(23, 59, 59, 999);
    return { start, end, label: t("common.dateRange", { start: formatTaskDate(start), end: formatTaskDate(end) }) };
  });
  const taskActivityDate = (task: Task): Date => new Date(task.updatedAt || task.createdAt);
  const taskIsInSprint = (task: Task): boolean => {
    const date = taskActivityDate(task);
    return date >= taskSprint.value.start && date <= taskSprint.value.end;
  };
  const visibleTasks = computed(() => tasks.value.filter((task) => {
    if (taskFilter.value !== "all" && task.status !== taskFilter.value) return false;
    if (taskSprintFilter.value === "current" && !taskIsInSprint(task)) return false;
    if (taskSprintFilter.value === "backlog" && (task.status !== "open" || taskActivityDate(task) >= taskSprint.value.start)) return false;
    if (!taskSearchTerm.value) return true;
    const projectName = task.projectId ? deps.projects.value.find((project) => project.id === task.projectId)?.name ?? "" : "";
    return [task.title, task.details ?? "", projectName].some((value) => value.toLocaleLowerCase("pt-BR").includes(taskSearchTerm.value));
  }));
  const taskStats = computed(() => {
    const open = tasks.value.filter((task) => task.status === "open").length;
    const completed = tasks.value.filter((task) => task.status === "completed").length;
    const high = tasks.value.filter((task) => task.status === "open" && task.priority === "high").length;
    const sprint = tasks.value.filter(taskIsInSprint).length;
    const projectCount = new Set(tasks.value.map((task) => task.projectId).filter(Boolean)).size;
    return { open, completed, high, sprint, projectCount, progress: tasks.value.length ? Math.round((completed / tasks.value.length) * 100) : 0 };
  });
  const taskBoardColumns = computed<TaskBoardColumn[]>(() => {
    if (taskBoardGroup.value === "priority") {
      return [
        { key: "high", label: t("tasks.highPriority"), icon: "icon-[lucide--flame]", tone: "high", tasks: visibleTasks.value.filter((task) => task.priority === "high") },
        { key: "normal", label: t("tasks.normalPriority"), icon: "icon-[lucide--minus]", tone: "normal", tasks: visibleTasks.value.filter((task) => task.priority === "normal") },
        { key: "low", label: t("tasks.lowPriority"), icon: "icon-[lucide--feather]", tone: "low", tasks: visibleTasks.value.filter((task) => task.priority === "low") }
      ];
    }
    return [
      { key: "open", label: t("tasks.todo"), icon: "icon-[lucide--inbox]", tone: "open", tasks: visibleTasks.value.filter((task) => task.status === "open") },
      { key: "completed", label: t("tasks.filterCompleted"), icon: "icon-[lucide--circle-check]", tone: "completed", tasks: visibleTasks.value.filter((task) => task.status === "completed") }
    ];
  });

  async function loadTasks() {
    try {
      tasks.value = await request<Task[]>("/v1/tasks");
      pageError.value = "";
    } catch (error: unknown) {
      pageError.value = error instanceof Error ? error.message : t("tasks.loadFailed");
    }
  }

  async function createTask(): Promise<boolean> {
    if (!taskForm.title.trim()) return false;
    try {
      const created = await request<Task>("/v1/tasks", { method: "POST", body: JSON.stringify({ title: taskForm.title, details: taskForm.details || undefined, priority: taskForm.priority, ...(taskForm.projectId ? { projectId: taskForm.projectId } : {}) }) });
      tasks.value.unshift(created);
      taskForm.title = "";
      taskForm.details = "";
      taskForm.priority = "normal";
      taskForm.projectId = "";
      return true;
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("tasks.createFailed"));
      return false;
    }
  }

  async function toggleTask(task: Task) {
    try {
      const updated = await request<Task>(`/v1/tasks/${task.id}`, { method: "PATCH", body: JSON.stringify({ status: task.status === "open" ? "completed" : "open" }) });
      tasks.value = tasks.value.map((item) => item.id === updated.id ? updated : item);
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("tasks.updateFailed"));
    }
  }

  function taskProjectName(task: Task): string {
    return task.projectId ? deps.projects.value.find((project) => project.id === task.projectId)?.name ?? t("tasks.projectRemoved") : t("tasks.personal");
  }

  function taskPriorityLabel(priority: Task["priority"]): string {
    return priority === "high" ? t("tasks.high") : priority === "low" ? t("tasks.low") : t("tasks.normal");
  }

  async function deleteTask(task: Task) {
    if (!(await confirmDialog({ title: t("tasks.removeTitle"), message: t("tasks.removeMessage", { title: task.title }), confirmLabel: t("common.remove"), danger: true }))) return;
    try {
      await request<void>(`/v1/tasks/${task.id}`, { method: "DELETE" });
      tasks.value = tasks.value.filter((item) => item.id !== task.id);
    } catch (error: unknown) {
      activity.value.push(error instanceof Error ? error.message : t("tasks.removeFailed"));
    }
  }

  return {
    tasks,
    taskForm,
    taskView,
    taskSprintFilter,
    taskBoardGroup,
    taskFilter,
    taskSearch,
    focusedTaskId,
    taskFilters,
    taskSearchTerm,
    taskSprint,
    visibleTasks,
    taskStats,
    taskBoardColumns,
    loadTasks,
    createTask,
    toggleTask,
    taskProjectName,
    taskPriorityLabel,
    deleteTask
  };
}
