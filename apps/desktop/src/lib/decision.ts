import { decisionHeadline, fieldLabel } from "./decisionCopy.js";

export interface DecisionText { title: string; warning: string; fields: Array<{ name: string; value: string }> }

/** The Core writes `Confirmar tool: {json}`, clipped at 400 characters. A clipped payload is shown raw under a headline that uses none of it. */
export function readDecision(description: string, toolName: string): DecisionText {
  const start = description.indexOf(`Confirmar ${toolName}`);
  if (start < 0) return { title: description, warning: "", fields: [] };
  const warning = description.slice(0, start).replace("⚠️", "").trim();
  const rest = description.slice(start + `Confirmar ${toolName}`.length);
  if (!rest) return { title: decisionHeadline(toolName, {}), warning, fields: [] };
  const payload = rest.replace(/^: /, "");
  try {
    const args: unknown = JSON.parse(payload);
    if (typeof args !== "object" || args === null || Array.isArray(args)) throw new TypeError("arguments are not an object");
    return { title: decisionHeadline(toolName, { ...args }), warning, fields: Object.entries(args).map(([name, value]) => ({ name: fieldLabel(name), value: typeof value === "string" ? value : JSON.stringify(value) })) };
  } catch {
    return { title: decisionHeadline(toolName, {}), warning, fields: [{ name: "Pedido (pode estar cortado)", value: payload }] };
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
  if (minutes <= 0) return "O prazo para decidir acabou";
  return minutes < 60 ? `Expira em ${minutes} min` : `Expira em ${Math.round(minutes / 60)} h`;
}
