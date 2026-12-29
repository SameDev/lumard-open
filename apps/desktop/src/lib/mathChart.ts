import { t } from "../i18n/index.js";
const WIDTH = 640;
const HEIGHT = 330;
const PLOT = { left: 56, top: 36, right: 620, bottom: 274 };
const MAX_SERIES = 4;
const MAX_POINTS = 201;

type Point = { x: number; y: number | null };
type Series = { label: string; points: Point[] };

function escapeHtml(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function formatTick(value: number): string {
  if (Object.is(value, -0)) return "0";
  return Number(value.toPrecision(3)).toString();
}

function makePath(points: Point[], x: (value: number) => number, y: (value: number) => number): string[] {
  const segments: Point[][] = [];
  let current: Point[] = [];
  for (const point of points) {
    if (finite(point.x) && finite(point.y)) current.push(point);
    else if (current.length) {
      segments.push(current);
      current = [];
    }
  }
  if (current.length) segments.push(current);
  return segments.flatMap((segment) => {
    const coords = segment.map((point) => x(point.x).toFixed(2) + "," + y(point.y!).toFixed(2));
    if (coords.length === 1) {
      const [cx, cy] = coords[0]!.split(",");
      return ['<circle class="math-chart-point" cx="' + cx + '" cy="' + cy + '" r="3" />'];
    }
    return ['<polyline class="math-chart-series" points="' + coords.join(" ") + '" />'];
  });
}

/** Validates a small chart payload and renders it as self-contained SVG. */
export function renderMathChart(source: string): string | null {
  let data: unknown;
  try {
    data = JSON.parse(source);
  } catch {
    return null;
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) return null;
  const chart = data as Record<string, unknown>;
  if (!Array.isArray(chart.series) || chart.series.length < 1 || chart.series.length > MAX_SERIES) return null;
  const series: Series[] = [];
  for (const entry of chart.series) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) return null;
    const raw = entry as Record<string, unknown>;
    if (typeof raw.label !== "string" || !Array.isArray(raw.points) || raw.points.length < 2 || raw.points.length > MAX_POINTS) return null;
    const points: Point[] = [];
    for (const point of raw.points) {
      if (!point || typeof point !== "object" || Array.isArray(point)) return null;
      const candidate = point as Record<string, unknown>;
      if (!finite(candidate.x) || (candidate.y !== null && !finite(candidate.y))) return null;
      points.push({ x: candidate.x, y: candidate.y as number | null });
    }
    series.push({ label: raw.label, points });
  }

  const allPoints = series.flatMap((item) => item.points.filter((point) => point.y !== null));
  if (!allPoints.length) return null;
  let minX = Math.min(...allPoints.map((point) => point.x));
  let maxX = Math.max(...allPoints.map((point) => point.x));
  let minY = Math.min(...allPoints.map((point) => point.y!));
  let maxY = Math.max(...allPoints.map((point) => point.y!));
  if (minX === maxX) { minX -= 1; maxX += 1; }
  if (minY === maxY) {
    const padding = Math.abs(minY) * 0.1 || 1;
    minY -= padding;
    maxY += padding;
  } else {
    const padding = (maxY - minY) * 0.08;
    minY -= padding;
    maxY += padding;
  }
  const x = (value: number) => PLOT.left + ((value - minX) / (maxX - minX)) * (PLOT.right - PLOT.left);
  const y = (value: number) => PLOT.bottom - ((value - minY) / (maxY - minY)) * (PLOT.bottom - PLOT.top);
  const grid = Array.from({ length: 5 }, (_, index) => {
    const ratio = index / 4;
    const gx = PLOT.left + ratio * (PLOT.right - PLOT.left);
    const gy = PLOT.top + ratio * (PLOT.bottom - PLOT.top);
    const xValue = minX + ratio * (maxX - minX);
    const yValue = maxY - ratio * (maxY - minY);
    return '<line class="math-chart-grid" x1="' + gx + '" y1="' + PLOT.top + '" x2="' + gx + '" y2="' + PLOT.bottom + '" />' +
      '<line class="math-chart-grid" x1="' + PLOT.left + '" y1="' + gy + '" x2="' + PLOT.right + '" y2="' + gy + '" />' +
      '<text class="math-chart-tick" x="' + gx + '" y="' + (PLOT.bottom + 18) + '" text-anchor="middle">' + formatTick(xValue) + '</text>' +
      '<text class="math-chart-tick" x="' + (PLOT.left - 8) + '" y="' + (gy + 4) + '" text-anchor="end">' + formatTick(yValue) + '</text>';
  }).join("");
  const paths = series.map((item, index) => makePath(item.points, x, y).map((path) =>
    path.replaceAll('class="math-chart-series"', 'class="math-chart-series series-' + index + '"')
      .replaceAll('class="math-chart-point"', 'class="math-chart-point series-' + index + '"')
  ).join("")).join("");
  const title = typeof chart.title === "string" ? chart.title : t("markdown.chart");
  const xLabel = typeof chart.xLabel === "string" ? chart.xLabel : "x";
  const yLabel = typeof chart.yLabel === "string" ? chart.yLabel : "y";
  const legend = series.map((item, index) =>
    '<span class="math-chart-legend-item series-' + index + '"><i></i>' + escapeHtml(item.label) + '</span>'
  ).join("");
  const midY = (PLOT.top + PLOT.bottom) / 2;
  return '<figure class="math-chart"><figcaption>' + escapeHtml(title) +
    '</figcaption><svg class="math-chart-svg" role="img" aria-label="' + escapeHtml(title) +
    '" viewBox="0 0 ' + WIDTH + ' ' + HEIGHT + '" xmlns="http://www.w3.org/2000/svg"><g>' + grid +
    '</g><line class="math-chart-axis" x1="' + PLOT.left + '" y1="' + PLOT.bottom + '" x2="' + PLOT.right +
    '" y2="' + PLOT.bottom + '" /><line class="math-chart-axis" x1="' + PLOT.left + '" y1="' + PLOT.top +
    '" x2="' + PLOT.left + '" y2="' + PLOT.bottom + '" />' + paths +
    '<text class="math-chart-label" x="' + ((PLOT.left + PLOT.right) / 2) + '" y="' + (HEIGHT - 8) +
    '" text-anchor="middle">' + escapeHtml(xLabel) + '</text><text class="math-chart-label" x="14" y="' +
    midY + '" text-anchor="middle" transform="rotate(-90 14 ' + midY + ')">' + escapeHtml(yLabel) +
    '</text></svg><div class="math-chart-legend">' + legend + '</div></figure>';
}
