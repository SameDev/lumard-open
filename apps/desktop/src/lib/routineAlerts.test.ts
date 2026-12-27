import { describe, expect, it } from "vitest";
import type { RoutineAlert } from "@lumard/contracts";
import { describeDays, isSkippedToday, padTime } from "./routineAlerts.js";

const alert: RoutineAlert = {
  id: "1", title: "Dormir", message: "Cama", timeOfDay: "22:30", weekdays: ["seg"], enabled: true,
  skipDate: "2026-10-05", lastFiredDate: null, createdAt: "", updatedAt: ""
};

describe("routine alert helpers", () => {
  it("summarises the days", () => {
    expect(describeDays(["seg", "ter", "qua", "qui", "sex"])).toBe("seg a sex");
    expect(describeDays(["seg", "ter", "qua", "qui", "sex", "sab", "dom"])).toBe("todos os dias");
    expect(describeDays(["qui", "seg"])).toBe("Seg, Qui");
  });

  it("recognises today's skip in local time only", () => {
    expect(isSkippedToday(alert, new Date(2026, 9, 5, 23, 59))).toBe(true);
    expect(isSkippedToday(alert, new Date(2026, 9, 6, 0, 1))).toBe(false);
  });

  it("pads the hour", () => {
    expect(padTime("6:15")).toBe("06:15");
  });
});
