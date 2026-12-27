import type { FocusOutcome, FocusSession, FocusState } from "@lumard/contracts";

export const focusStateLabels: Record<FocusState, string> = {
  focusing: "Foco",
  short_break: "Pausa curta",
  long_break: "Pausa longa",
  paused: "Pausado",
  ended: "Encerrada",
  cancelled: "Cancelada",
  expired: "Parou no limite"
};

export const focusOutcomeLabels: Record<FocusOutcome, string> = {
  completed: "Concluído",
  partial: "Parcial",
  blocked: "Bloqueado",
  abandoned: "Abandonado"
};

export const focusPresetLabels = {
  deep: "Desenvolvimento profundo · 50/10 · 3 ciclos",
  admin: "Tarefa administrativa · 25/5 · 4 ciclos",
  study: "Estudo/leitura · 40/10 · 2 ciclos",
  custom: "Personalizado"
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
