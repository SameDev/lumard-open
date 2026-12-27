import { describe, expect, it } from "vitest";
import { appendTerminalChunk, stripAnsi } from "./ansi.js";

describe("terminal text", () => {
  it("strips colors and cursor sequences", () => {
    expect(stripAnsi("\u001b[31merro\u001b[0m \u001b[2K\u001b]0;titulo\u0007ok")).toBe("erro ok");
  });

  it("builds lines, treating carriage return as a rewrite of the current line", () => {
    let lines = appendTerminalChunk([], "build 10%\rbuild 60%\rbuild 100%\nfim\n", 10);
    expect(lines).toEqual(["build 100%", "fim", ""]);
    lines = appendTerminalChunk(lines, "abc\b\bX", 10);
    expect(lines.at(-1)).toBe("aX");
  });

  it("keeps only the newest lines", () => {
    expect(appendTerminalChunk([], "1\n2\n3\n4\n", 2)).toEqual(["4", ""]);
  });
});
