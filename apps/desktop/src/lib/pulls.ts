import { t, type MessageKey } from "../i18n/index.js";
import type { PullRequest } from "@lumard/contracts";

const ciTexts: Record<PullRequest["ci"], MessageKey | null> = { none: null, running: "pulls.ciRunning", passed: "pulls.ciPassed", failed: "pulls.ciFailed" };
const reviewTexts: Record<PullRequest["review"], MessageKey | null> = { none: null, required: "pulls.reviewRequired", approved: "pulls.approved", changes_requested: "pulls.changesRequested" };

const translated = (key: MessageKey | null) => (key ? t(key) : "");

export const ciText = (ci: PullRequest["ci"]) => translated(ciTexts[ci]);

export type PullTone = "bad" | "running" | "good" | "quiet";

export function pullTone(pull: PullRequest): PullTone {
  if (pull.ci === "failed" || pull.conflicting || pull.review === "changes_requested") return "bad";
  if (pull.ci === "running") return "running";
  return pull.ci === "passed" ? "good" : "quiet";
}

export function pullState(pull: PullRequest): string {
  const ci = pull.ci === "failed" && pull.failedChecks.length ? t("pulls.ciFailedChecks", { checks: pull.failedChecks.join(", ") }) : ciText(pull.ci);
  return [pull.draft ? t("pulls.draft") : "", ci, translated(reviewTexts[pull.review]), pull.conflicting ? t("pulls.conflict") : ""].filter(Boolean).join(" · ") || t("pulls.noCi");
}

const toneOrder: PullTone[] = ["bad", "running", "good", "quiet"];

/** What needs the user first; drafts last, since nobody waits for them. */
export function sortPulls(pulls: PullRequest[]): PullRequest[] {
  const rank = (pull: PullRequest) => (pull.draft ? toneOrder.length : toneOrder.indexOf(pullTone(pull)));
  return [...pulls].sort((a, b) => rank(a) - rank(b) || b.updatedAt.localeCompare(a.updatedAt));
}
