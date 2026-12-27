export type Vec3 = [number, number, number];
export interface Wireframe {
  vertices: Vec3[];
  edges: Array<[number, number]>;
}

export const cube: Wireframe = {
  vertices: [[-1, -1, -1], [1, -1, -1], [1, 1, -1], [-1, 1, -1], [-1, -1, 1], [1, -1, 1], [1, 1, 1], [-1, 1, 1]],
  edges: [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]]
};

export const octahedron: Wireframe = {
  vertices: [[1.3, 0, 0], [-1.3, 0, 0], [0, 1.3, 0], [0, -1.3, 0], [0, 0, 1.3], [0, 0, -1.3]],
  edges: [[0, 2], [0, 3], [0, 4], [0, 5], [1, 2], [1, 3], [1, 4], [1, 5], [2, 4], [4, 3], [3, 5], [5, 2]]
};

export function rotate([x, y, z]: Vec3, angleX: number, angleY: number): Vec3 {
  const cosY = Math.cos(angleY);
  const sinY = Math.sin(angleY);
  const x1 = x * cosY + z * sinY;
  const z1 = -x * sinY + z * cosY;
  const cosX = Math.cos(angleX);
  const sinX = Math.sin(angleX);
  return [x1, y * cosX - z1 * sinX, y * sinX + z1 * cosX];
}

export function perspective([x, y, z]: Vec3, scale: number, distance = 4): { x: number; y: number; depth: number } {
  const factor = distance / (distance - z);
  return { x: x * factor * scale, y: y * factor * scale, depth: z };
}

export function lerp(from: number, to: number, amount: number): number {
  return from + (to - from) * amount;
}

export function orbit(seconds: number, index: number, count: number, radius: number): Vec3 {
  const angle = seconds * 1.6 + (index / count) * Math.PI * 2;
  return [Math.cos(angle) * radius, Math.sin(angle * 0.7) * radius * 0.35, Math.sin(angle) * radius];
}

export type ChatCubeMode = "idle" | "typing" | "thinking" | "tool" | "streaming";
