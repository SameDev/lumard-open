import type { PullRequest } from "@lumard/contracts";

const ciTexts: Record<PullRequest["ci"], string> = { none: "", running: "CI rodando", passed: "CI passou", failed: "CI falhou" };
const reviewTexts: Record<PullRequest["review"], string> = { none: "", required: "espera revisão", approved: "aprovado", changes_requested: "pediram mudanças" };

export const ciText = (ci: PullRequest["ci"]) => ciTexts[ci];

export type PullTone = "bad" | "running" | "good" | "quiet";

export function pullTone(pull: PullRequest): PullTone {
  if (pull.ci === "failed" || pull.conflicting || pull.review === "changes_requested") return "bad";
  if (pull.ci === "running") return "running";
  return pull.ci === "passed" ? "good" : "quiet";
}

export function pullState(pull: PullRequest): string {
  const ci = pull.ci === "failed" && pull.failedChecks.length ? `CI falhou: ${pull.failedChecks.join(", ")}` : ciText(pull.ci);
  return [pull.draft ? "rascunho" : "", ci, reviewTexts[pull.review], pull.conflicting ? "conflito com a base" : ""].filter(Boolean).join(" · ") || "sem CI";
}

const toneOrder: PullTone[] = ["bad", "running", "good", "quiet"];

/** What needs the user first; drafts last, since nobody waits for them. */
export function sortPulls(pulls: PullRequest[]): PullRequest[] {
  const rank = (pull: PullRequest) => (pull.draft ? toneOrder.length : toneOrder.indexOf(pullTone(pull)));
  return [...pulls].sort((a, b) => rank(a) - rank(b) || b.updatedAt.localeCompare(a.updatedAt));
}
