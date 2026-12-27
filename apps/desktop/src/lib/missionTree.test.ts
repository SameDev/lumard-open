import { describe, expect, it } from "vitest";
import type { Project } from "@lumard/contracts";
import { buildMissionTree, canDropOn, countProjects, movedGroupPath, projectGroupPaths, rebaseGroupPath } from "./missionTree.js";

function project(name: string, groupPath: string | null): Project {
  return { id: name, slug: name, name, path: "/x", repositoryUrl: null, defaultBranch: null, preferredAgent: null, obsidianNotePath: null, settingsJson: null, groupPath, createdAt: "", updatedAt: "" };
}

describe("buildMissionTree", () => {
  it("keeps ungrouped projects at the root", () => {
    const tree = buildMissionTree([project("Lumard", null)]);
    expect(tree.groups).toEqual([]);
    expect(tree.projects.map((item) => item.name)).toEqual(["Lumard"]);
  });

  it("nests groups by path and sorts them by name", () => {
    const tree = buildMissionTree([project("Loja", "Estúdio/Clientes"), project("Portal", "Estúdio/Clientes"), project("Site", "Estúdio"), project("Clínica", "Agência")]);
    expect(tree.groups.map((group) => group.name)).toEqual(["Agência", "Estúdio"]);
    const studio = tree.groups[1]!;
    expect(studio.projects.map((item) => item.name)).toEqual(["Site"]);
    expect(studio.groups[0]?.path).toBe("Estúdio/Clientes");
    expect(studio.groups[0]?.projects.map((item) => item.name)).toEqual(["Loja", "Portal"]);
    expect(countProjects(studio)).toBe(3);
  });
});

describe("projectGroupPaths", () => {
  it("lists every ancestor path once", () => {
    expect(projectGroupPaths([project("a", "Estúdio/Clientes"), project("b", "Estúdio"), project("c", null)])).toEqual(["Estúdio", "Estúdio/Clientes"]);
  });
});

describe("drag helpers", () => {
  it("blocks no-op and cyclic drops", () => {
    expect(canDropOn({ kind: "project", id: "a", groupPath: "Estúdio" }, "Estúdio")).toBe(false);
    expect(canDropOn({ kind: "project", id: "a", groupPath: "Estúdio" }, "")).toBe(true);
    expect(canDropOn({ kind: "group", path: "Estúdio" }, "Estúdio/Clientes")).toBe(false);
    expect(canDropOn({ kind: "group", path: "Estúdio/Clientes" }, "Estúdio")).toBe(false);
    expect(canDropOn({ kind: "group", path: "Estúdio/Clientes" }, "")).toBe(true);
  });

  it("rebases group paths under a new parent", () => {
    expect(movedGroupPath("Estúdio/Clientes", "Agência")).toBe("Agência/Clientes");
    expect(movedGroupPath("Clientes", "")).toBe("Clientes");
    expect(rebaseGroupPath("Estúdio/Clientes/Loja", "Estúdio/Clientes", "Agência/Clientes")).toBe("Agência/Clientes/Loja");
    expect(rebaseGroupPath("Estúdio/Clientes", "Estúdio/Clientes", "Agência/Clientes")).toBe("Agência/Clientes");
  });
});
