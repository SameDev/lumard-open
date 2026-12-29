import type { Confirmation } from "@lumard/contracts";

const ttlMs = { read: 5 * 60_000, write: 5 * 60_000, dangerous: 2 * 60_000 } as const;
/** The note is stored in the language of its time, so both are looked for. */
export const waitingMarkers = ["aguardando sua confirmação", "waiting for your confirmation"];

/**
 * The confirmation an assistant entry announced ("…aguardando sua
 * confirmação"), matched by when it was created (its TTL back from
 * expiresAt) and the tool name the note quotes — so the chat can stamp
 * what actually happened instead of leaving a resolved action reading as
 * pending.
 */
export function confirmationForMessage(content: string, createdAt: string, confirmations: Confirmation[]): Confirmation | null {
  if (!waitingMarkers.some((marker) => content.includes(marker))) return null;
  const sentAt = new Date(createdAt).getTime();
  const candidates = confirmations.filter((confirmation) => {
    const created = new Date(confirmation.expiresAt).getTime() - ttlMs[confirmation.risk];
    return created <= sentAt + 5_000 && created >= sentAt - 180_000;
  });
  return candidates.find((confirmation) => content.includes(confirmation.toolName)) ?? candidates[0] ?? null;
}
