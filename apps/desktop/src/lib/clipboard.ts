type ClipboardSource = {
  items?: ArrayLike<{ kind: string; type: string; getAsFile(): File | null }>;
  files?: ArrayLike<File>;
} | null | undefined;

type ClipboardReader = () => Promise<ReadonlyArray<{ types: readonly string[]; getType(type: string): Promise<Blob> }>>;

export function imageFromClipboardData(data: ClipboardSource): File | null {
  for (const item of Array.from(data?.items ?? [])) {
    if (item.kind !== "file" || !item.type.startsWith("image/")) continue;
    const file = item.getAsFile();
    if (file) return file;
  }
  return Array.from(data?.files ?? []).find((file) => file.type.startsWith("image/")) ?? null;
}

export async function readClipboardImage(read?: ClipboardReader): Promise<File | null> {
  const reader = read ?? (typeof navigator !== "undefined" && navigator.clipboard?.read ? () => navigator.clipboard.read() : undefined);
  if (!reader) return null;
  try {
    for (const entry of await reader()) {
      const type = entry.types.find((candidate) => candidate.startsWith("image/"));
      if (!type) continue;
      const blob = await entry.getType(type);
      return new File([blob], `imagem-colada-${Date.now()}.${type.split("/")[1]?.split("+")[0] || "png"}`, { type });
    }
  } catch {
    return null;
  }
  return null;
}

export function pasteHasText(data: { getData(format: string): string } | null | undefined): boolean {
  return Boolean(data?.getData("text/plain") || data?.getData("text/html"));
}

export type TerminalClipboardTarget = {
  getSelection(): string;
  paste(text: string): void;
};

export function terminalClipboardKeyHandler(target: TerminalClipboardTarget, clipboard: Pick<Clipboard, "readText" | "writeText"> | undefined = typeof navigator === "undefined" ? undefined : navigator.clipboard) {
  return (event: KeyboardEvent): boolean => {
    if (event.type !== "keydown" || !event.ctrlKey || !event.shiftKey || event.altKey || event.metaKey) return true;
    const key = event.key.toLowerCase();
    if (key === "c") {
      const selection = target.getSelection();
      if (selection && clipboard) void clipboard.writeText(selection).catch(() => undefined);
      event.preventDefault();
      return false;
    }
    if (key === "v") {
      event.preventDefault();
      if (clipboard) void clipboard.readText().then((text) => { if (text) target.paste(text); }).catch(() => undefined);
      return false;
    }
    return true;
  };
}
