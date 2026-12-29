import { t, type MessageKey } from "../i18n/index.js";
import type { RoutineAlert, Weekday } from "@lumard/contracts";

export const weekdays: Array<{ key: Weekday; label: MessageKey }> = [
  { key: "seg", label: "weekdays.mon" }, { key: "ter", label: "weekdays.tue" }, { key: "qua", label: "weekdays.wed" }, { key: "qui", label: "weekdays.thu" },
  { key: "sex", label: "weekdays.fri" }, { key: "sab", label: "weekdays.sat" }, { key: "dom", label: "weekdays.sun" }
];

export function describeDays(days: Weekday[]): string {
  if (days.length === 7) return t("weekdays.everyDay");
  const weekdaysOnly: Weekday[] = ["seg", "ter", "qua", "qui", "sex"];
  if (days.length === 5 && weekdaysOnly.every((day) => days.includes(day))) return t("weekdays.workdays");
  return weekdays.filter((day) => days.includes(day.key)).map((day) => t(day.label)).join(", ");
}

export function isSkippedToday(alert: RoutineAlert, today: Date): boolean {
  const local = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  return alert.skipDate === local;
}

export function padTime(value: string): string {
  const [hour = "", minute = ""] = value.split(":");
  return `${hour.padStart(2, "0")}:${minute}`;
}
