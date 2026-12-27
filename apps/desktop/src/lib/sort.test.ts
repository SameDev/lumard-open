import { describe, expect, it } from "vitest";
import { compareBy, nextSort } from "./sort.js";

describe("sorting", () => {
  it("starts a new column in its first direction and flips on repeat", () => {
    const state = { key: "name" as "name" | "cpu", dir: "asc" as const };
    expect(nextSort(state, "cpu", "desc")).toEqual({ key: "cpu", dir: "desc" });
    expect(nextSort(state, "name")).toEqual({ key: "name", dir: "desc" });
  });

  it("orders numbers and natural text, keeping missing values last either way", () => {
    const rows = [{ n: "b10", v: 2 }, { n: "b2", v: null }, { n: "a", v: 9 }];
    expect(rows.slice().sort(compareBy("asc", (row) => row.n)).map((row) => row.n)).toEqual(["a", "b2", "b10"]);
    expect(rows.slice().sort(compareBy("desc", (row) => row.v)).map((row) => row.v)).toEqual([9, 2, null]);
    expect(rows.slice().sort(compareBy("asc", (row) => row.v)).map((row) => row.v)).toEqual([2, 9, null]);
  });
});
