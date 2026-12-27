import type { Project } from "@lumard/contracts";

export interface MissionGroup {
  name: string;
  path: string;
  groups: MissionGroup[];
  projects: Project[];
}

export interface MissionTree {
  groups: MissionGroup[];
  projects: Project[];
}

export function buildMissionTree(projects: Project[]): MissionTree {
  const root: MissionTree = { groups: [], projects: [] };
  for (const project of projects) {
    const segments = (project.groupPath ?? "").split("/").filter(Boolean);
    let level: MissionTree = root;
    let path = "";
    for (const segment of segments) {
      path = path ? `${path}/${segment}` : segment;
      let group = level.groups.find((candidate) => candidate.path === path);
      if (!group) {
        group = { name: segment, path, groups: [], projects: [] };
        level.groups.push(group);
      }
      level = group;
    }
    level.projects.push(project);
  }
  sortGroups(root.groups);
  return root;
}

function sortGroups(groups: MissionGroup[]) {
  groups.sort((left, right) => left.name.localeCompare(right.name, "pt-BR", { sensitivity: "base" }));
  for (const group of groups) sortGroups(group.groups);
}

export function countProjects(group: MissionGroup): number {
  return group.projects.length + group.groups.reduce((sum, child) => sum + countProjects(child), 0);
}

export function projectGroupPaths(projects: Project[]): string[] {
  const paths = new Set<string>();
  for (const project of projects) {
    const segments = (project.groupPath ?? "").split("/").filter(Boolean);
    segments.forEach((_, index) => paths.add(segments.slice(0, index + 1).join("/")));
  }
  return [...paths].sort((left, right) => left.localeCompare(right, "pt-BR", { sensitivity: "base" }));
}

export type MissionDragSource =
  | { kind: "project"; id: string; groupPath: string }
  | { kind: "group"; path: string };

export const maxGroupDepth = 4;

export const maxGroupSegmentLength = 40;

export function parentGroupPath(path: string): string {
  const index = path.lastIndexOf("/");
  return index === -1 ? "" : path.slice(0, index);
}

export function canDropOn(source: MissionDragSource, targetPath: string): boolean {
  if (source.kind === "project") return source.groupPath !== targetPath;
  return source.path !== targetPath && !targetPath.startsWith(`${source.path}/`) && parentGroupPath(source.path) !== targetPath;
}

export function movedGroupPath(path: string, targetPath: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  return targetPath ? `${targetPath}/${name}` : name;
}

export function rebaseGroupPath(groupPath: string, from: string, to: string): string {
  return groupPath === from ? to : `${to}${groupPath.slice(from.length)}`;
}

export function pathDepth(path: string): number {
  return path.split("/").filter(Boolean).length;
}
