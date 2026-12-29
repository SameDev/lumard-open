export type VoiceStageName = "idle" | "listening" | "thinking" | "responding" | "speaking" | "muted" | "offline";

export type EleMood = VoiceStageName | "working" | "happy" | "alert" | "error" | "curious" | "sleeping";

export function asciiSpectrum(levels: number[], columns: number, rows: number): string[] {
  const padded = Array.from({ length: columns }, (_, index) => levels[index - (columns - levels.length)] ?? 0);
  return Array.from({ length: rows }, (_, row) => {
    const threshold = (rows - row) / rows;
    return padded
      .map((level) => (level >= threshold - 0.5 / rows ? "#" : row === rows - 1 ? "_" : " "))
      .join("");
  });
}
