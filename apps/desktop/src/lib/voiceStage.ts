export type VoiceStageName = "idle" | "listening" | "thinking" | "responding" | "speaking" | "muted" | "offline";

export type EnaMood = VoiceStageName | "working" | "happy" | "alert" | "error" | "curious" | "sleeping";

export type EnaTint = "dim" | "accent" | "ok" | "warn" | "danger";

export interface MaskPose {
  eye: number;
  mouth: number;
  circle: number;
  square: number;
  tilt: number;
  tint: EnaTint;
  live: boolean;
  eyeLeft?: number;
  eyeRight?: number;
}

const clamp = (value: number) => Math.min(1, Math.max(0, value));

export function maskPose(stage: EnaMood, level: number): MaskPose {
  const amount = clamp(level);
  switch (stage) {
    case "listening":
      return { eye: 1, mouth: 0.08, circle: 1 + amount * 0.7, square: 1, tilt: 2.5, tint: "accent", live: true, eyeLeft: 1, eyeRight: 1.05 };
    case "thinking":
    case "responding":
      return { eye: 1, mouth: 0.08, circle: 1, square: 1, tilt: -3, tint: "accent", live: true, eyeLeft: 0.95, eyeRight: 1.05 };
    case "working":
      return { eye: 0.7, mouth: 0.08, circle: 1, square: 1, tilt: -4, tint: "accent", live: true, eyeLeft: 0.65, eyeRight: 0.75 };
    case "speaking":
      return { eye: 1, mouth: 0.1 + amount * 0.9, circle: 1, square: 1 + amount * 0.35, tilt: 0, tint: "accent", live: true, eyeLeft: 1, eyeRight: 1 };
    case "happy":
      return { eye: 0.45, mouth: 0.75, circle: 1.15, square: 1, tilt: 3, tint: "ok", live: true, eyeLeft: 0.45, eyeRight: 0.45 };
    case "alert":
      return { eye: 1.15, mouth: 0.25, circle: 1, square: 1.12, tilt: 0, tint: "warn", live: true, eyeLeft: 1.1, eyeRight: 1.25 };
    case "error":
      return { eye: 0.85, mouth: 0.5, circle: 0.85, square: 1, tilt: -6, tint: "danger", live: true, eyeLeft: 1.1, eyeRight: 0.65 };
    case "curious":
      return { eye: 1.05, mouth: 0.12, circle: 1, square: 1, tilt: 6, tint: "accent", live: false, eyeLeft: 1, eyeRight: 1.18 };
    case "sleeping":
      return { eye: 0.05, mouth: 0.03, circle: 0.9, square: 1, tilt: 4, tint: "dim", live: false, eyeLeft: 0.05, eyeRight: 0.05 };
    case "muted":
    case "offline":
      return { eye: 0.1, mouth: 0.04, circle: 1, square: 1, tilt: 0, tint: "dim", live: false, eyeLeft: 0.1, eyeRight: 0.1 };
    default:
      return { eye: 1, mouth: 0.08, circle: 1, square: 1, tilt: 0, tint: "dim", live: false, eyeLeft: 1, eyeRight: 1 };
  }
}

export function asciiSpectrum(levels: number[], columns: number, rows: number): string[] {
  const padded = Array.from({ length: columns }, (_, index) => levels[index - (columns - levels.length)] ?? 0);
  return Array.from({ length: rows }, (_, row) => {
    const threshold = (rows - row) / rows;
    return padded
      .map((level) => (level >= threshold - 0.5 / rows ? "#" : row === rows - 1 ? "_" : " "))
      .join("");
  });
}
