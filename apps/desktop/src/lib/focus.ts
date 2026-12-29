import type { MessageKey } from "../i18n/index.js";
import type { FocusOutcome, FocusSession, FocusState } from "@lumard/contracts";

export const focusStateLabels: Record<FocusState, MessageKey> = {
  focusing: "nav.focus",
  short_break: "focus.shortBreak",
  long_break: "focus.longBreak",
  paused: "focus.paused",
  ended: "focus.ended",
  cancelled: "focus.cancelled",
  expired: "focus.expired"
};

export const focusOutcomeLabels: Record<FocusOutcome, MessageKey> = {
  completed: "focus.completed",
  partial: "focus.partial",
  blocked: "focus.blocked",
  abandoned: "focus.abandoned"
};

export const focusPresetLabels = {
  deep: "focus.presetDeep",
  admin: "focus.presetAdmin",
  study: "focus.presetStudy",
  custom: "focus.presetCustom"
} as const;

export function isActiveState(state: FocusState): boolean {
  return state === "focusing" || state === "short_break" || state === "long_break" || state === "paused";
}

export function needsResult(session: FocusSession): boolean {
  return (session.state === "ended" || session.state === "expired") && session.outcome === null;
}

/** Seconds left in the current phase, counted from the server's end timestamp so a stale screen never drifts. */
export function secondsLeft(session: FocusSession, nowMs: number): number | null {
  if (session.state === "paused") return session.remainingSecs;
  if (!session.phaseEndsAt || !isActiveState(session.state)) return null;
  return Math.max(0, Math.ceil((new Date(session.phaseEndsAt).getTime() - nowMs) / 1000));
}

export function formatCountdown(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const minutes = Math.floor(seconds / 60);
  const rest = String(seconds % 60).padStart(2, "0");
  if (minutes >= 60) return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}:${rest}`;
  return `${String(minutes).padStart(2, "0")}:${rest}`;
}
