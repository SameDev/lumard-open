import { describe, expect, it } from "vitest";
import { cubeFaces, project } from "./isoProject.js";

describe("project", () => {
  it("sends +x right-down and +y left-down", () => {
    const right = project(1, 0, 0, 10);
    const left = project(0, 1, 0, 10);
    expect(right.x).toBeGreaterThan(0);
    expect(left.x).toBeLessThan(0);
    expect(right.y).toBeCloseTo(left.y);
    expect(right.y).toBeGreaterThan(0);
  });

  it("lifts with z", () => {
    expect(project(0, 0, 1, 10).y).toBeLessThan(project(0, 0, 0, 10).y);
  });
});

describe("cubeFaces", () => {
  it("centres the cube on its footprint and half its height", () => {
    const faces = cubeFaces(0, 0, 1, 10);
    expect(faces.center.x).toBeCloseTo(0);
    expect(faces.bounds.minY).toBeLessThan(faces.center.y);
    expect(faces.bounds.maxY).toBeGreaterThan(faces.center.y);
  });

  it("moves along the grid by the projection of the offset", () => {
    const first = cubeFaces(0, 0, 1, 10);
    const second = cubeFaces(2, 0, 1, 10);
    expect(second.center.x).toBeGreaterThan(first.center.x);
    expect(second.center.y).toBeGreaterThan(first.center.y);
  });
});
