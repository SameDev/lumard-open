import { highlightLines } from "./codeBlock.js";

/**
 * Highlighted HTML for every line of a unified diff, indexed like
 * `text.split("\n")`. Each hunk is highlighted as two whole snippets (the old
 * side and the new side), so multi-line comments and strings colour correctly.
 * Header and hunk lines come back escaped and uncoloured.
 */
export function highlightDiff(text: string, language: string | null): string[] {
  const lines = text.split("\n");
  const result = lines.map((line) => line.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;"));
  const firstHunk = lines.findIndex((line) => line.startsWith("@@"));
  if (!language) return result.map((html, index) => (firstHunk >= 0 && index > firstHunk && !(lines[index] ?? "").startsWith("@@") ? html.slice(1) : html));

  let start = -1;
  const settle = (end: number) => {
    if (start < 0) return;
    const oldSide: Array<{ line: number; text: string }> = [];
    const newSide: Array<{ line: number; text: string }> = [];
    for (let index = start + 1; index < end; index += 1) {
      const line = lines[index] ?? "";
      const body = line.slice(1);
      if (line.startsWith("-")) oldSide.push({ line: index, text: body });
      else if (line.startsWith("+")) newSide.push({ line: index, text: body });
      else {
        oldSide.push({ line: index, text: body });
        newSide.push({ line: index, text: body });
      }
    }
    const oldHtml = highlightLines(oldSide.map((item) => item.text).join("\n"), language);
    const newHtml = highlightLines(newSide.map((item) => item.text).join("\n"), language);
    oldSide.forEach((item, position) => {
      if ((lines[item.line] ?? "").startsWith("-")) result[item.line] = oldHtml[position] ?? "";
    });
    newSide.forEach((item, position) => {
      result[item.line] = newHtml[position] ?? "";
    });
  };

  lines.forEach((line, index) => {
    if (line.startsWith("@@")) {
      settle(index);
      start = index;
    }
  });
  settle(lines.length);
  return result;
}
