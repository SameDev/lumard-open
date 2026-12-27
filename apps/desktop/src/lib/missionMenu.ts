import { ref } from "vue";

export type MissionMenuTarget =
  | { kind: "project"; id: string }
  | { kind: "group"; path: string };

export const missionMenu = ref<{ x: number; y: number; target: MissionMenuTarget } | null>(null);
export const missionRenaming = ref<string | null>(null);

export function missionKey(target: MissionMenuTarget): string {
  return target.kind === "project" ? `project:${target.id}` : `group:${target.path}`;
}

export function openMissionMenu(x: number, y: number, target: MissionMenuTarget) {
  missionMenu.value = { x, y, target };
}

export function closeMissionMenu() {
  missionMenu.value = null;
}
