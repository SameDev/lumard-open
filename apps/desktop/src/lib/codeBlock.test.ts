import { describe, expect, it } from "vitest";
import { formatCode, renderCodeBlock, resolveLanguage, highlightLine, highlightLines, languageForPath } from "./codeBlock.js";

describe("code blocks", () => {
  it("resolves aliases and ignores unknown languages", () => {
    expect(resolveLanguage("ts")).toBe("typescript");
    expect(resolveLanguage("Rust title")).toBe("rust");
    expect(resolveLanguage("klingon")).toBeNull();
    expect(resolveLanguage(undefined)).toBeNull();
  });

  it("pretty-prints valid JSON, trims, and leaves invalid JSON alone", () => {
    expect(formatCode('{"a":1,"b":[2]}\n\n', "json")).toBe('{\n  "a": 1,\n  "b": [\n    2\n  ]\n}');
    expect(formatCode("{nope\n", "json")).toBe("{nope");
    expect(formatCode("\n\nlet x = 1;  \n\n", "typescript")).toBe("let x = 1;");
  });

  it("highlights known languages and escapes everything else", () => {
    const highlighted = renderCodeBlock("const a = 1;", "ts");
    expect(highlighted).toContain("hljs-keyword");
    expect(highlighted).toContain('class="code-copy"');
    expect(highlighted).toContain("1 linha<");
    const plain = renderCodeBlock("<script>alert(1)</script>", undefined);
    expect(plain).not.toContain("<script>");
    expect(plain).toContain("&lt;script&gt;");
    expect(plain).toContain(">texto<");
  });
});

describe("languageForPath and highlightLine", () => {
  it("picks a language from the file extension", () => {
    expect(languageForPath("src/main.rs")).toBe("rust");
    expect(languageForPath("apps/App.vue")).toBe("xml");
    expect(languageForPath("Makefile")).toBeNull();
  });

  it("highlights a line and never lets markup through", () => {
    const html = highlightLine('const a = "<img src=x onerror=alert(1)>";', "typescript");
    expect(html).toContain("hljs-keyword");
    expect(html).not.toContain("<img");
    expect(highlightLine("<script>x</script>", null)).toBe("&lt;script&gt;x&lt;/script&gt;");
  });
});

describe("highlightLines", () => {
  it("colours every line of a multi-line comment and keeps tags balanced", () => {
    const lines = highlightLines("/* um\n   dois\n   tres */\nconst a = 1;", "typescript");
    expect(lines).toHaveLength(4);
    for (const line of lines.slice(0, 3)) expect(line).toContain("hljs-comment");
    for (const line of lines) {
      expect((line.match(/<span/g) ?? []).length).toBe((line.match(/<\/span>/g) ?? []).length);
    }
    expect(lines[3]).toContain("hljs-keyword");
  });

  it("escapes plain text when there is no language", () => {
    expect(highlightLines("<b>\nx", null)).toEqual(["&lt;b&gt;", "x"]);
  });
});
