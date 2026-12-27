import { describe, expect, it } from "vitest";
import { asciiSpectrum, maskPose } from "./voiceStage.js";

describe("maskPose", () => {
  it("grows the circle with the mic level while listening", () => {
    expect(maskPose("listening", 0).circle).toBe(1);
    expect(maskPose("listening", 1).circle).toBeGreaterThan(1.5);
  });

  it("opens the mouth with the voice level while speaking", () => {
    expect(maskPose("speaking", 0.9).mouth).toBeGreaterThan(maskPose("speaking", 0.1).mouth);
  });

  it("keeps idle, muted and offline unlit, shutting the eyes only for muted and offline", () => {
    for (const stage of ["idle", "muted", "offline"] as const) {
      const pose = maskPose(stage, 1);
      expect(pose.live).toBe(false);
      expect(pose.circle).toBe(1);
    }
    expect(maskPose("idle", 0).eye).toBe(1);
    expect(maskPose("muted", 0).eye).toBeLessThan(0.2);
    expect(maskPose("offline", 0).eye).toBeLessThan(0.2);
  });

  it("clamps levels outside 0..1", () => {
    expect(maskPose("speaking", 9).mouth).toBeLessThanOrEqual(1);
    expect(maskPose("listening", -3).circle).toBe(1);
  });

  it("supports asymmetric eye poses across expressive moods", () => {
    const curious = maskPose("curious", 0);
    expect(curious.eyeRight).toBeGreaterThan(curious.eyeLeft ?? 1);
    expect(curious.tilt).toBe(6);

    const error = maskPose("error", 0);
    expect(error.eyeLeft).toBeGreaterThan(error.eyeRight ?? 1);
    expect(error.tilt).toBe(-6);

    const thinking = maskPose("thinking", 0);
    expect(thinking.tilt).toBe(-3);

    const idle = maskPose("idle", 0);
    expect(idle.eyeLeft).toBe(idle.eyeRight);
    expect(idle.tilt).toBe(0);
  });
});

describe("asciiSpectrum", () => {
  it("draws a baseline when there is no level", () => {
    const rows = asciiSpectrum([], 6, 3);
    expect(rows).toEqual(["      ", "      ", "______"]);
  });

  it("raises columns by level and right-aligns the history", () => {
    const rows = asciiSpectrum([1, 0.4], 4, 4);
    expect(rows[0]).toBe("  # ");
    expect(rows[3]).toBe("__##");
  });
});
