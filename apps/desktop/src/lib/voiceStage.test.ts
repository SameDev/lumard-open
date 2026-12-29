import { describe, expect, it } from "vitest";
import { asciiSpectrum } from "./voiceStage.js";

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
