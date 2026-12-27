// eslint-disable-next-line no-control-regex -- terminal escape sequences are control characters by definition
const escapePattern = /\u001b\[[0-?]*[ -/]*[@-~]|\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)|\u001b[()][A-Za-z0-9]|\u001b[=>NOPXZc]/g;

export function stripAnsi(value: string): string {
  return value.replace(escapePattern, "");
}

/** Applies a chunk of terminal output to a list of text lines: `\n` starts a line, `\r` rewinds the current one. */
export function appendTerminalChunk(lines: string[], chunk: string, maxLines: number): string[] {
  const next = lines.length ? [...lines] : [""];
  for (const char of stripAnsi(chunk)) {
    if (char === "\n") next.push("");
    else if (char === "\r") next[next.length - 1] = "";
    else if (char === "\b") next[next.length - 1] = (next.at(-1) ?? "").slice(0, -1);
    else if (char >= " " || char === "\t") next[next.length - 1] = (next.at(-1) ?? "") + char;
  }
  return next.slice(-maxLines);
}
