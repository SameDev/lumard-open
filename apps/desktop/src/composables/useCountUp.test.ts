import { describe, expect, it } from "vitest";
import { easeOutCubic } from "./useCountUp.js";

describe("easeOutCubic", () => {
  it("starts at 0, ends at 1 and decelerates", () => {
    expect(easeOutCubic(0)).toBe(0);
    expect(easeOutCubic(1)).toBe(1);
    expect(easeOutCubic(0.5) - easeOutCubic(0.25)).toBeGreaterThan(easeOutCubic(1) - easeOutCubic(0.75));
  });
});
