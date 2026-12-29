<script setup lang="ts">
import { t } from "../i18n/index.js";
import { computed } from "vue";
import DOMPurify from "dompurify";
import { Marked } from "marked";
import { renderCodeBlock } from "../lib/codeBlock.js";
import { normalizeMathMarkdown } from "../lib/mathNotation.js";

const props = withDefaults(defineProps<{ content: string; streaming?: boolean }>(), { streaming: false });

function escapeHtml(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

const markdown = new Marked({
  renderer: {
    html({ text }) {
      return escapeHtml(text);
    },
    code({ text, lang }) {
      return renderCodeBlock(text, lang);
    },
  },
});

const rendered = computed(() => DOMPurify.sanitize(markdown.parse(normalizeMathMarkdown(props.content), { async: false }), {
  ALLOWED_TAGS: ["a", "blockquote", "br", "button", "circle", "code", "del", "div", "em", "figcaption", "figure", "g", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "li", "line", "ol", "p", "polyline", "pre", "span", "strong", "svg", "table", "tbody", "td", "text", "th", "thead", "tr", "ul"],
  ALLOWED_ATTR: ["align", "aria-label", "class", "cx", "cy", "href", "points", "r", "role", "text-anchor", "title", "transform", "type", "viewBox", "xmlns", "x", "x1", "x2", "y", "y1", "y2"],
  ALLOW_DATA_ATTR: false,
}));

async function onClick(event: MouseEvent) {
  const button = (event.target as HTMLElement | null)?.closest<HTMLButtonElement>(".code-copy");
  const code = button?.closest(".code-block")?.querySelector("code")?.textContent;
  if (!button || code === undefined || code === null) return;
  try {
    await navigator.clipboard.writeText(code);
    button.textContent = t("common.copied");
    button.classList.add("copied");
  } catch {
    button.textContent = t("common.failed");
  }
  window.setTimeout(() => { button.textContent = t("common.copy"); button.classList.remove("copied"); }, 1500);
}
</script>

<template>
  <div class="markdown-content" :class="{ 'is-streaming': streaming }" @click="onClick">
    <div v-html="rendered" />
    <span v-if="streaming" class="cursor">▋</span>
  </div>
</template>
