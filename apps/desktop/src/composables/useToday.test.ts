import { describe, expect, it } from "vitest";
import { clockLabel } from "./useToday.js";

describe("clockLabel", () => {
  it("shows a dash when there is no time", () => {
    expect(clockLabel(null)).toBe("—");
    expect(clockLabel(undefined)).toBe("—");
  });

  it("formats an instant as hours and minutes", () => {
    expect(clockLabel(new Date(2026, 9, 7, 9, 5).toISOString())).toBe("09:05");
  });
});
