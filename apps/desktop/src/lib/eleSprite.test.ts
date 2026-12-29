import { describe, expect, it } from "vitest";
import { eleLayers, elePose, type ElePose } from "./eleSprite.js";

const still = { x: 0, y: 0 };
const everyPose: ElePose[] = ["calm", "waiting", "working", "thinking", "happy", "error", "sleeping", "speaking"];
const drawing = (pose: ElePose, tick = 0, gaze = still, dark = false) => JSON.stringify(eleLayers(pose, tick, gaze, dark));

describe("elePose", () => {
  it("shows a pending decision, an error and a lost Core as different poses", () => {
    expect(elePose("alert")).toBe("waiting");
    expect(elePose("error")).toBe("error");
    expect(elePose("offline")).toBe("sleeping");
    expect(elePose("idle")).toBe("calm");
  });
});

describe("eleLayers", () => {
  it("keeps every pose distinguishable without animation", () => {
    expect(new Set(everyPose.map((pose) => drawing(pose))).size).toBe(everyPose.length);
  });

  it("stays inside the 28x24 view box", () => {
    const outside: string[] = [];
    for (const pose of everyPose) {
      for (let tick = 0; tick < 24; tick++) {
        for (const { path } of eleLayers(pose, tick, { x: 1, y: 1 }, true)) {
          for (const [, x, y] of path.matchAll(/M(-?\d+) (-?\d+)h/g)) {
            if (Number(x) < -1 || Number(x) >= 27 || Number(y) < 0 || Number(y) >= 24) outside.push(`${pose} ${tick}: ${x},${y}`);
          }
        }
      }
    }
    expect(outside).toEqual([]);
  });

  it("follows the pointer only with open eyes", () => {
    expect(drawing("calm", 0, { x: 1, y: 0 })).not.toBe(drawing("calm"));
    expect(drawing("sleeping", 0, { x: 1, y: 0 })).toBe(drawing("sleeping"));
  });
});
