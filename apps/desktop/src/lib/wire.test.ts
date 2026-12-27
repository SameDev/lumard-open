import { describe, expect, it } from "vitest";
import { cube, lerp, octahedron, orbit, perspective, rotate } from "./wire.js";

describe("wireframes", () => {
  it("keeps every edge pointing at a real vertex", () => {
    for (const shape of [cube, octahedron]) {
      for (const [from, to] of shape.edges) {
        expect(shape.vertices[from]).toBeDefined();
        expect(shape.vertices[to]).toBeDefined();
      }
    }
    expect(cube.edges).toHaveLength(12);
  });

  it("rotates without changing length", () => {
    const [x, y, z] = rotate([1, 1, 1], 0.7, 1.3);
    expect(Math.hypot(x, y, z)).toBeCloseTo(Math.sqrt(3));
  });

  it("makes closer points larger", () => {
    expect(perspective([1, 0, 1], 10).x).toBeGreaterThan(perspective([1, 0, -1], 10).x);
  });

  it("lerps between values", () => {
    expect(lerp(0, 10, 0.25)).toBe(2.5);
  });

  it("keeps orbiting bodies on their radius in the horizontal plane", () => {
    const [x, , z] = orbit(1.7, 1, 3, 2);
    expect(Math.hypot(x, z)).toBeCloseTo(2);
  });
});
