import type { RoutineAlert, Weekday } from "@lumard/contracts";

export const weekdays: Array<{ key: Weekday; label: string }> = [
  { key: "seg", label: "Seg" }, { key: "ter", label: "Ter" }, { key: "qua", label: "Qua" }, { key: "qui", label: "Qui" },
  { key: "sex", label: "Sex" }, { key: "sab", label: "Sáb" }, { key: "dom", label: "Dom" }
];

export function describeDays(days: Weekday[]): string {
  if (days.length === 7) return "todos os dias";
  const weekdaysOnly: Weekday[] = ["seg", "ter", "qua", "qui", "sex"];
  if (days.length === 5 && weekdaysOnly.every((day) => days.includes(day))) return "seg a sex";
  return weekdays.filter((day) => days.includes(day.key)).map((day) => day.label).join(", ");
}

export function isSkippedToday(alert: RoutineAlert, today: Date): boolean {
  const local = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  return alert.skipDate === local;
}

export function padTime(value: string): string {
  const [hour = "", minute = ""] = value.split(":");
  return `${hour.padStart(2, "0")}:${minute}`;
}
