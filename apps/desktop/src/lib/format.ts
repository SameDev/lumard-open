import { t } from "../i18n/index.js";
/** Three-letter mission code for a project: first, second and last consonant ("Lumard" → LMD). */
export function missionCode(name: string): string {
  const letters = name.normalize("NFD").replace(/[^a-zA-Z]/g, "").toUpperCase();
  const consonants = [...new Set(letters.replace(/[AEIOU]/g, ""))].join("");
  if (consonants.length >= 3) return `${consonants[0]}${consonants[1]}${consonants[consonants.length - 1]}`;
  return letters.padEnd(3, "X").slice(0, 3);
}

export function formatBytes(value: number): string {
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${Math.round(value / 1024)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

// Reduz uma resposta em Markdown a texto corrido falável — última linha de
// defesa antes do Piper (ou da voz do navegador): o modo de voz já instrui
// o modelo a não produzir marcação, mas uma mensagem antiga do histórico ou
// um texto que escapou da instrução ainda pode chegar aqui com `#`, `*`,
// tabelas etc., que seriam lidos literalmente. Blocos de código e tabelas
// não têm uma leitura falada razoável, então viram um aviso curto em vez de
// serem lidos caractere por caractere.
export function stripMarkdownForSpeech(content: string): string {
  let text = content;
  text = text.replace(/```[\s\S]*?```/g, ` ${t("wire.spokenCode")} `);
  text = text.replace(/(?:^[ \t]{0,3}\|.*\|[ \t]*$\n?){2,}/gm, ` ${t("wire.spokenTable")} `);
  text = text.replace(/`([^`]+)`/g, "$1");
  text = text.replace(/^[ \t]{0,3}#{1,6}[ \t]+(.+)$/gm, "$1. ");
  text = text.replace(/^[ \t]{0,3}>[ \t]?(.*)$/gm, "$1");
  text = text.replace(/^[ \t]{0,3}[-*_]{3,}[ \t]*$/gm, "");
  text = text.replace(/^[ \t]*[-*+][ \t]+(.+)$/gm, "$1. ");
  text = text.replace(/^[ \t]*\d+[.)][ \t]+(.+)$/gm, "$1. ");
  text = text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1");
  text = text.replace(/[*_]{1,3}([^*_]+)[*_]{1,3}/g, "$1");
  text = text.replace(/\n{2,}/g, ". ");
  text = text.replace(/\n/g, " ");
  text = text.replace(/\.{2,}/g, ".");
  return text.replace(/[ \t]{2,}/g, " ").trim();
}
