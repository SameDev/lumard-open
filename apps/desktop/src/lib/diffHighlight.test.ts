import { describe, expect, it } from "vitest";
import { highlightDiff } from "./diffHighlight.js";

const diff = ["--- a/a.ts", "+++ b/a.ts", "@@ -1,4 +1,4 @@", " /* nota", "-   velha */", "+   nova */", " const a = 1;"].join("\n");

describe("highlightDiff", () => {
  it("colours a comment that continues across removed, added and context lines", () => {
    const html = highlightDiff(diff, "typescript");
    expect(html).toHaveLength(7);
    expect(html[3]).toContain("hljs-comment");
    expect(html[4]).toContain("hljs-comment");
    expect(html[5]).toContain("hljs-comment");
    expect(html[6]).toContain("hljs-keyword");
  });

  it("leaves headers and hunk lines uncoloured and escaped", () => {
    const html = highlightDiff("--- a/<x>\n@@ -1 +1 @@\n+a", "typescript");
    expect(html[0]).toBe("--- a/&lt;x&gt;");
    expect(html[1]).toBe("@@ -1 +1 @@");
  });

  it("strips the diff marker and escapes when the language is unknown", () => {
    expect(highlightDiff("@@ -1 +1 @@\n+<b>", null)).toEqual(["@@ -1 +1 @@", "&lt;b&gt;"]);
  });
});
