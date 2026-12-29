export interface DecisionText { title: string; warning: string; fields: Array<{ name: string; value: string }> }

/** The Core writes `Confirmar tool: {json}`, clipped at 400 characters. Anything that does not parse whole is shown raw. */
export function readDecision(description: string, toolName: string): DecisionText {
  const start = description.indexOf(`Confirmar ${toolName}`);
  if (start < 0) return { title: description, warning: "", fields: [] };
  const warning = description.slice(0, start).replace("⚠️", "").trim();
  const rest = description.slice(start + `Confirmar ${toolName}`.length);
  if (!rest) return { title: `Executar ${toolName}?`, warning, fields: [] };
  try {
    const args: unknown = JSON.parse(rest.replace(/^: /, ""));
    if (typeof args !== "object" || args === null) throw new TypeError("arguments are not an object");
    return { title: `Executar ${toolName}?`, warning, fields: Object.entries(args).map(([name, value]) => ({ name, value: typeof value === "string" ? value : JSON.stringify(value) })) };
  } catch {
    return { title: description.slice(start), warning, fields: [] };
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
