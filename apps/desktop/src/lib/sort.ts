export type SortDir = "asc" | "desc";
export type SortState<K extends string> = { key: K; dir: SortDir };

export function nextSort<K extends string>(current: SortState<K>, key: K, firstDir: SortDir = "asc"): SortState<K> {
  if (current.key !== key) return { key, dir: firstDir };
  return { key, dir: current.dir === "asc" ? "desc" : "asc" };
}

export function compareBy<T>(dir: SortDir, value: (item: T) => string | number | null): (left: T, right: T) => number {
  const sign = dir === "asc" ? 1 : -1;
  return (left, right) => {
    const a = value(left);
    const b = value(right);
    if (a === null && b === null) return 0;
    if (a === null) return 1;
    if (b === null) return -1;
    if (typeof a === "number" && typeof b === "number") return (a - b) * sign;
    return String(a).localeCompare(String(b), "pt-BR", { numeric: true }) * sign;
  };
}
