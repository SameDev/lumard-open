import { t } from "../i18n/index.js";
import { decisionHeadline, fieldLabel } from "./decisionCopy.js";

export interface DecisionText { title: string; warning: string; fields: Array<{ name: string; value: string }> }

/** The Core writes `Confirmar tool: {json}` (`Confirm tool` in English), clipped at 400 characters. A clipped payload is shown raw under a headline that uses none of it. */
export function readDecision(description: string, toolName: string): DecisionText {
  const marker = [`Confirmar ${toolName}`, `Confirm ${toolName}`].find((text) => description.includes(text));
  if (!marker) return { title: description, warning: "", fields: [] };
  const start = description.indexOf(marker);
  const warning = description.slice(0, start).replace("⚠️", "").trim();
  const rest = description.slice(start + marker.length);
  if (!rest) return { title: decisionHeadline(toolName, {}), warning, fields: [] };
  const payload = rest.replace(/^: /, "");
  try {
    const args: unknown = JSON.parse(payload);
    if (typeof args !== "object" || args === null || Array.isArray(args)) throw new TypeError("arguments are not an object");
    return { title: decisionHeadline(toolName, { ...args }), warning, fields: Object.entries(args).map(([name, value]) => ({ name: fieldLabel(name), value: typeof value === "string" ? value : JSON.stringify(value) })) };
  } catch {
    return { title: decisionHeadline(toolName, {}), warning, fields: [{ name: t("decision.rawRequest"), value: payload }] };
  }
}

/** Descriptions come from tools and can be a full paragraph: size follows length. */
export function decisionSize(text: string): "short" | "medium" | "long" {
  if (text.length <= 48) return "short";
  return text.length <= 140 && !text.includes("\n") ? "medium" : "long";
}

export function expiryText(expiresAt: string, now: number): string {
  const minutes = Math.ceil((Date.parse(expiresAt) - now) / 60_000);
  if (Number.isNaN(minutes)) return "";
  if (minutes <= 0) return t("decision.deadlineOver");
  return minutes < 60 ? t("decision.expiresMinutes", { minutes }) : t("decision.expiresHours", { hours: Math.round(minutes / 60) });
}
