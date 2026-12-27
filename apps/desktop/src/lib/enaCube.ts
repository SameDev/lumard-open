import type { EnaMood, EnaTint } from "./voiceStage.js";

export interface CubePose {
  speed: number;
  inner: number;
  travel: number;
  orbiters: number;
  fracture: number;
  ring: number;
  alpha: number;
  gap: number;
  tint: EnaTint;
  link: "off" | "flow" | "broken";
}

export type CubePoseNumbers = Omit<CubePose, "tint" | "link">;

export const enaPalette = { blue: "#2c5dff", yellow: "#ffe600" } as const;

export const cubeFaces: ReadonlyArray<readonly [number, number, number, number]> = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [3, 2, 6, 7], [0, 3, 7, 4], [1, 2, 6, 5]];

export const isGlancing = (mood: EnaMood) => isBusyMood(mood) || mood === "speaking";

const base: CubePose = { speed: 0.45, inner: 0, travel: 0, orbiters: 0, fracture: 0, ring: 0, alpha: 1, gap: 18, tint: "dim", link: "off" };

export function cubePose(mood: EnaMood): CubePose {
  switch (mood) {
    case "curious":
      return { ...base, speed: 0.9, gap: 16 };
    case "listening":
      return { ...base, speed: 0.7, ring: 1, gap: 14, tint: "accent" };
    case "thinking":
      return { ...base, speed: 3.2, inner: 1, travel: 1, gap: 8, tint: "accent", link: "flow" };
    case "responding":
      return { ...base, speed: 1.8, inner: 1, travel: 1, gap: 10, tint: "accent", link: "flow" };
    case "speaking":
      return { ...base, speed: 1.2, ring: 1, gap: 12, tint: "accent" };
    case "working":
      return { ...base, speed: 1.6, travel: 1, orbiters: 3, gap: 10, tint: "accent", link: "flow" };
    case "happy":
      return { ...base, speed: 1, gap: 14, tint: "ok" };
    case "alert":
      return { ...base, speed: 0.8, ring: 1, gap: 14, tint: "warn" };
    case "error":
      return { ...base, speed: 0.12, fracture: 1, gap: 26, tint: "danger", link: "broken" };
    case "sleeping":
      return { ...base, speed: 0.12, alpha: 0.45, gap: 20 };
    case "muted":
      return { ...base, speed: 0.2, alpha: 0.6, gap: 20 };
    case "offline":
      return { ...base, speed: 0, alpha: 0.3, gap: 20 };
    default:
      return base;
  }
}

export const isBusyMood = (mood: EnaMood) => mood === "thinking" || mood === "responding" || mood === "working";

export function edgeJitter(index: number, tick: number): number {
  const value = Math.sin(index * 12.9898 + tick * 78.233) * 43758.5453;
  return value - Math.floor(value);
}

export function approach(pose: CubePoseNumbers, target: CubePoseNumbers, amount: number): CubePoseNumbers {
  return {
    speed: pose.speed + (target.speed - pose.speed) * amount,
    inner: pose.inner + (target.inner - pose.inner) * amount,
    travel: pose.travel + (target.travel - pose.travel) * amount,
    orbiters: pose.orbiters + (target.orbiters - pose.orbiters) * amount,
    fracture: pose.fracture + (target.fracture - pose.fracture) * amount,
    ring: pose.ring + (target.ring - pose.ring) * amount,
    alpha: pose.alpha + (target.alpha - pose.alpha) * amount,
    gap: pose.gap + (target.gap - pose.gap) * amount
  };
}
