import { t } from "../i18n/index.js";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import markdown from "highlight.js/lib/languages/markdown";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { renderMathChart } from "./mathChart.js";

const languages = { bash, css, diff, go, ini, javascript, json, markdown, python, rust, sql, typescript, xml, yaml };
for (const [name, definition] of Object.entries(languages)) hljs.registerLanguage(name, definition);

const aliases: Record<string, string> = {
  sh: "bash", shell: "bash", zsh: "bash", console: "bash",
  js: "javascript", jsx: "javascript", mjs: "javascript",
  ts: "typescript", tsx: "typescript",
  vue: "xml", html: "xml", svg: "xml",
  rs: "rust", py: "python", yml: "yaml", toml: "ini", md: "markdown", patch: "diff", jsonc: "json"
};

const labels: Record<string, string> = { bash: "bash", javascript: "js", typescript: "ts", xml: "html", ini: "toml", markdown: "md", python: "py", rust: "rust" };

function escapeHtml(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

export function resolveLanguage(raw: string | undefined): string | null {
  const name = (raw ?? "").trim().split(/\s+/)[0]?.toLowerCase() ?? "";
  const resolved = aliases[name] ?? name;
  return hljs.getLanguage(resolved) ? resolved : null;
}

export function formatCode(code: string, language: string | null): string {
  const trimmed = code.replace(/\s+$/u, "").replace(/^\n+/u, "");
  if (language === "json") {
    try {
      return JSON.stringify(JSON.parse(trimmed), null, 2);
    } catch {
      return trimmed;
    }
  }
  return trimmed;
}

export function renderCodeBlock(code: string, lang: string | undefined): string {
  const languageName = (lang ?? "").trim().split(/\s+/)[0]?.toLowerCase();
  if (languageName === "chart" || languageName === "plot") {
    return renderMathChart(code) ?? `<div class="chart-error">${t("markdown.invalidChart")}</div>`;
  }
  const language = resolveLanguage(lang);
  const formatted = formatCode(code, language);
  const body = language ? hljs.highlight(formatted, { language, ignoreIllegals: true }).value : escapeHtml(formatted);
  const label = language ? (labels[language] ?? language) : (lang?.trim().split(/\s+/)[0] || t("markdown.text"));
  const lines = formatted.split("\n").length;
  return `<div class="code-block"><div class="code-head"><span class="code-lang">${escapeHtml(label)}</span><span class="code-lines">${lines} ${lines === 1 ? t("markdown.lineOne") : t("markdown.lineMany")}</span><button type="button" class="code-copy" aria-label="${t("markdown.copyCode")}">${t("common.copy")}</button></div><pre><code class="hljs">${body}</code></pre></div>`;
}

export function languageForPath(path: string): string | null {
  const extension = path.includes(".") ? path.slice(path.lastIndexOf(".") + 1) : "";
  return resolveLanguage(extension);
}

export function highlightLine(line: string, language: string | null): string {
  if (!language || !line.trim()) return escapeHtml(line);
  return hljs.highlight(line, { language, ignoreIllegals: true }).value;
}

/**
 * Highlights a whole snippet and returns one HTML string per line, closing the
 * spans open at each line break and reopening them on the next, so a comment
 * or string that spans lines is coloured on every line.
 */
export function highlightLines(code: string, language: string | null): string[] {
  if (!language) return code.split("\n").map(escapeHtml);
  const html = hljs.highlight(code, { language, ignoreIllegals: true }).value;
  const lines: string[] = [];
  const open: string[] = [];
  let current = "";
  for (const token of html.split(/(<span[^>]*>|<\/span>|\n)/)) {
    if (token === "\n") {
      lines.push(current + "</span>".repeat(open.length));
      current = open.join("");
    } else {
      if (token.startsWith("<span")) open.push(token);
      else if (token === "</span>") open.pop();
      current += token;
    }
  }
  lines.push(current + "</span>".repeat(open.length));
  return lines;
}
