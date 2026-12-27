export interface Point {
  x: number;
  y: number;
}

const cos30 = Math.cos(Math.PI / 6);

export function project(x: number, y: number, z: number, scale: number): Point {
  return { x: (x - y) * cos30 * scale, y: ((x + y) * 0.5 - z) * scale };
}

export function toPoints(points: Point[]): string {
  return points.map((point) => `${point.x.toFixed(1)},${point.y.toFixed(1)}`).join(" ");
}

export interface CubeFaces {
  top: string;
  left: string;
  right: string;
  center: Point;
  bounds: { minX: number; maxX: number; minY: number; maxY: number };
}

export function cubeFaces(gridX: number, gridY: number, height: number, scale: number): CubeFaces {
  const at = (dx: number, dy: number, z: number) => project(gridX + dx, gridY + dy, z, scale);
  const top = [at(0, 0, height), at(1, 0, height), at(1, 1, height), at(0, 1, height)];
  const left = [at(0, 1, 0), at(1, 1, 0), at(1, 1, height), at(0, 1, height)];
  const right = [at(1, 0, 0), at(1, 1, 0), at(1, 1, height), at(1, 0, height)];
  const all = [...top, ...left, ...right];
  return {
    top: toPoints(top),
    left: toPoints(left),
    right: toPoints(right),
    center: at(0.5, 0.5, height / 2),
    bounds: {
      minX: Math.min(...all.map((point) => point.x)),
      maxX: Math.max(...all.map((point) => point.x)),
      minY: Math.min(...all.map((point) => point.y)),
      maxY: Math.max(...all.map((point) => point.y))
    }
  };
}
