import { describe, expect, it } from "vitest";
import { approach, cubeFaces, cubePose, edgeJitter, isBusyMood, isGlancing } from "./enaCube.js";
import type { EnaMood } from "./voiceStage.js";

const moods: EnaMood[] = ["idle", "listening", "thinking", "responding", "speaking", "muted", "offline", "working", "happy", "alert", "error", "curious", "sleeping"];

describe("cubePose", () => {
  it("spins fastest while thinking and docks closer to Ena", () => {
    const idle = cubePose("idle");
    const thinking = cubePose("thinking");
    expect(thinking.speed).toBeGreaterThan(idle.speed * 4);
    expect(thinking.inner).toBe(1);
    expect(thinking.gap).toBeLessThan(idle.gap);
    expect(thinking.link).toBe("flow");
  });

  it("breaks the cube and the link on error", () => {
    const error = cubePose("error");
    expect(error.fracture).toBe(1);
    expect(error.tint).toBe("danger");
    expect(error.link).toBe("broken");
    expect(error.speed).toBeLessThan(cubePose("idle").speed);
  });

  it("keeps idle, thinking and error distinguishable", () => {
    const signatures = ["idle", "thinking", "error"].map((mood) => JSON.stringify(cubePose(mood as EnaMood)));
    expect(new Set(signatures).size).toBe(3);
  });

  it("dims when asleep, muted or offline", () => {
    for (const mood of ["sleeping", "muted", "offline"] as const) expect(cubePose(mood).alpha).toBeLessThan(1);
  });

  it("never leaves the gap negative so the cube cannot overlap Ena", () => {
    for (const mood of moods) expect(cubePose(mood).gap).toBeGreaterThan(0);
  });
});

describe("isBusyMood", () => {
  it("flags only processing moods", () => {
    expect(moods.filter(isBusyMood)).toEqual(["thinking", "responding", "working"]);
  });
});

describe("approach", () => {
  it("moves part of the way toward the target", () => {
    const { speed, inner } = approach({ ...cubePose("idle") }, { ...cubePose("thinking") }, 0.5);
    expect(speed).toBeCloseTo((0.45 + 3.2) / 2);
    expect(inner).toBeCloseTo(0.5);
  });
});

describe("edgeJitter", () => {
  it("stays in [0, 1) and is deterministic", () => {
    expect(edgeJitter(3, 7)).toBe(edgeJitter(3, 7));
    for (let index = 0; index < 12; index += 1) {
      const value = edgeJitter(index, 5);
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThan(1);
    }
  });
});

describe("cubeFaces", () => {
  it("covers every cube vertex exactly three times", () => {
    const counts = new Array<number>(8).fill(0);
    for (const face of cubeFaces) for (const vertex of face) counts[vertex] = (counts[vertex] ?? 0) + 1;
    expect(counts.every((count) => count === 3)).toBe(true);
  });

  it("makes Ena glance at the cube only while it is busy or she speaks", () => {
    expect(isGlancing("thinking")).toBe(true);
    expect(isGlancing("speaking")).toBe(true);
    expect(isGlancing("idle")).toBe(false);
  });
});
