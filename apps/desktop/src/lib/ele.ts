import { t } from "../i18n/index.js";
import type { LumardEvent } from "@lumard/contracts";
import type { EleMood } from "./voiceStage.js";

export interface EleReaction {
  mood: EleMood;
  bubble?: string;
  holdMs: number;
}

const short = (value: unknown, fallback: string) => {
  const text = typeof value === "string" ? value.trim() : "";
  return (text || fallback).slice(0, 72);
};

export function reactionForEvent(event: LumardEvent): EleReaction | null {
  const payload = event.payload;
  switch (event.type) {
    case "tool.started":
      return { mood: "working", holdMs: 4000 };
    case "tool.completed":
      return { mood: "happy", holdMs: 1400 };
    case "tool.failed":
      return { mood: "error", bubble: t("ele.toolFailed", { tool: short(payload.tool, t("ele.tool")) }), holdMs: 5000 };
    case "assistant.message.completed":
      return { mood: "happy", holdMs: 1600 };
    case "assistant.message.failed":
      return { mood: "error", bubble: short(payload.message, t("ele.answerFailed")), holdMs: 6000 };
    case "terminal.agent_needs_input":
      return { mood: "alert", bubble: t("ele.agentAsks", { agent: short(payload.title, t("common.agent")) }), holdMs: 8000 };
    case "terminal.agent_finished":
      if (payload.reason === "idle") return { mood: "alert", bubble: t("ele.agentIdle"), holdMs: 5000 };
      return payload.exitCode === 0
        ? { mood: "happy", bubble: t("ele.agentDone"), holdMs: 4000 }
        : { mood: "error", bubble: t("ele.agentError"), holdMs: 6000 };
    case "agent_run.checks_finished":
      return payload.passed === payload.total
        ? { mood: "happy", bubble: t("ele.checksPassed"), holdMs: 4000 }
        : { mood: "alert", bubble: t("ele.checksFailed"), holdMs: 6000 };
    case "project.commit_created":
      return { mood: "happy", bubble: t("ele.commitCreated"), holdMs: 3500 };
    case "ollama.pull.completed":
      return { mood: "happy", bubble: t("ele.modelPulled", { model: short(payload.model, "?") }), holdMs: 4000 };
    case "ollama.pull.failed":
      return { mood: "error", bubble: short(payload.message, t("ele.modelPullFailed")), holdMs: 6000 };
    case "system.notification":
      return { mood: "alert", bubble: short(payload.message ?? payload.title, t("ele.systemAlert")), holdMs: 6000 };
    default:
      return null;
  }
}

export const confirmationReactions = {
  pending: (count: number): EleReaction => ({ mood: "alert", bubble: count === 1 ? t("ele.oneDecision") : t("ele.manyDecisions", { count }), holdMs: 6000 }),
  resolved: (): EleReaction => ({ mood: "happy", bubble: t("ele.resolved"), holdMs: 2500 })
};

export const sleepAfterMs = 3 * 60_000;

export function resolveMood(base: EleMood, reaction: EleReaction | null, idleMs: number): EleMood {
  if (base === "offline" || base === "muted") return base;
  if (reaction) return reaction.mood;
  if (base === "idle" && idleMs >= sleepAfterMs) return "sleeping";
  return base;
}

export interface Gaze {
  x: number;
  y: number;
}

export function gazeToward(pointer: Gaze, box: { left: number; top: number; width: number; height: number }): Gaze {
  const dx = pointer.x - (box.left + box.width / 2);
  const dy = pointer.y - (box.top + box.height / 2);
  const reach = Math.max(box.width, box.height) * 1.5;
  const distance = Math.hypot(dx, dy);
  if (distance === 0) return { x: 0, y: 0 };
  const strength = Math.min(1, distance / reach);
  return { x: (dx / distance) * strength, y: (dy / distance) * strength };
}
