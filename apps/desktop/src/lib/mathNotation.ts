const TEX_COMMANDS: Record<string, string> = {
  "\\times": "×",
  "\\div": "÷",
  "\\cdot": "·",
  "\\leq": "≤",
  "\\le": "≤",
  "\\geq": "≥",
  "\\ge": "≥",
  "\\neq": "≠",
  "\\approx": "≈",
  "\\pm": "±",
  "\\pi": "π",
  "\\infty": "∞",
};

/** Keeps common math notation readable when a model emits TeX inside Markdown. */
export function normalizeMathNotation(text: string): string {
  let normalized = text;
  for (const [command, symbol] of Object.entries(TEX_COMMANDS)) {
    normalized = normalized.replaceAll(command, symbol);
  }
  normalized = normalized
    .replace(/\\frac\{([^{}]+)\}\{([^{}]+)\}/gu, "($1)/($2)")
    .replace(/\\sqrt\{([^{}]+)\}/gu, "√($1)")
    .replace(/\$\$([\s\S]+?)\$\$/gu, "$1")
    .replace(/\$([^$\n]+)\$/gu, "$1")
    .replace(/\\(?:left|right)\b/gu, "")
    .replaceAll("\\(", "")
    .replaceAll("\\)", "")
    .replaceAll("\\[", "")
    .replaceAll("\\]", "");
  return normalized;
}

/** Normalizes prose math without changing Markdown syntax or code samples. */
export function normalizeMathMarkdown(markdown: string): string {
  let fence: { marker: string; length: number } | null = null;
  return markdown.split("\n").map((line) => {
    const fenceMatch = line.match(/^\s*(`{3,}|~{3,})/u)?.[1];
    if (fenceMatch) {
      const marker = fenceMatch[0]!;
      if (!fence) fence = { marker, length: fenceMatch.length };
      else if (fence.marker === marker && fenceMatch.length >= fence.length) fence = null;
      return line;
    }
    if (fence) return line;
    return line.split(/(`+[^`]*`+)/gu)
      .map((segment, index) => index % 2 === 0 ? normalizeMathNotation(segment) : segment)
      .join("");
  }).join("\n");
}
