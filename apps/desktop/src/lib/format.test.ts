import { describe, expect, it } from "vitest";
import { formatBytes, missionCode, stripMarkdownForSpeech } from "./format.js";

describe("missionCode", () => {
  it("codes projects by first, second and last consonant", () => {
    expect(missionCode("Lumard")).toBe("LMD");
    expect(missionCode("finance")).toBe("FNC");
    expect(missionCode("music-hub")).toBe("MSB");
    expect(missionCode("Ana")).toBe("ANA");
    expect(missionCode("Loja Exemplo")).toBe("LJP");
  });
});

describe("formatBytes", () => {
  it("formats bytes, kilobytes and megabytes", () => {
    expect(formatBytes(500)).toBe("500 B");
    expect(formatBytes(2048)).toBe("2 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
  });
});

describe("stripMarkdownForSpeech", () => {
  it("leaves plain text untouched", () => {
    expect(stripMarkdownForSpeech("Tudo certo por aqui.")).toBe("Tudo certo por aqui.");
  });

  it("strips bold, italic and inline code markers", () => {
    expect(stripMarkdownForSpeech("Isso é **importante**, *bem* importante, e `isso` também.")).toBe(
      "Isso é importante, bem importante, e isso também.",
    );
  });

  it("strips headings and blockquotes, turning the heading into a spoken pause", () => {
    expect(stripMarkdownForSpeech("# Título\n> uma citação")).toBe("Título. uma citação");
  });

  it("strips list markers and separates items with a spoken pause", () => {
    expect(stripMarkdownForSpeech("- primeiro item\n- segundo item\n1. terceiro item")).toBe(
      "primeiro item. segundo item. terceiro item.",
    );
  });

  it("keeps a link's text and drops the url", () => {
    expect(stripMarkdownForSpeech("veja [a documentação](https://example.com/docs)")).toBe(
      "veja a documentação",
    );
  });

  it("replaces a fenced code block with a short spoken note", () => {
    const input = "Segue o trecho:\n```ts\nconst x = 1;\n```\nSó isso.";
    expect(stripMarkdownForSpeech(input)).toBe("Segue o trecho: (trecho de código, veja o texto) Só isso.");
  });

  it("collapses a markdown table into a single spoken note", () => {
    const input = "| a | b |\n| - | - |\n| 1 | 2 |\nFim.";
    expect(stripMarkdownForSpeech(input)).toBe("(tabela, veja o texto) Fim.");
  });

  it("turns a paragraph break into a single spoken pause, without doubling punctuation", () => {
    expect(stripMarkdownForSpeech("Primeiro parágrafo.\n\nSegundo parágrafo.")).toBe(
      "Primeiro parágrafo. Segundo parágrafo.",
    );
  });
});
