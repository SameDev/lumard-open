import { t, type MessageKey } from "../i18n/index.js";
import type { AgentHistoryTurn } from "@lumard/contracts";
import { agentNames, type MissionGroup, type MissionItem } from "./mission.js";

export type SegmentState = "done" | "running" | "waiting" | "failed";
export interface TimelineSegment { state: SegmentState; left: number; width: number }
export interface TimelineRow { key: string; project: string; agent: string; group: MissionGroup | "past"; label: string; segments: TimelineSegment[] }
export interface Timeline { hours: Array<{ label: string; left: number }>; now: number; rows: TimelineRow[] }

const hourMs = 3_600_000;
const labels: Record<TimelineRow["group"], MessageKey> = { needsYou: "timeline.waiting", working: "timeline.running", done: "timeline.ready", open: "timeline.open", past: "timeline.closed" };
const order: Array<TimelineRow["group"]> = ["needsYou", "working", "done", "open", "past"];

/** Only what the Lumard saw: finished requests from the day's history plus the current stretch of each live session. */
export function buildTimeline(items: MissionItem[], turns: AgentHistoryTurn[], now: number): Timeline {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  const live = items.filter((item) => (item.group === "needsYou" || item.group === "working") && item.since);
  const starts = [...turns.map((turn) => Date.parse(turn.startedAt)), ...live.map((item) => Date.parse(item.since ?? ""))].filter((at) => at >= midnight && at <= now);
  const earliest = Math.min(now - 3 * hourMs, ...starts);
  const from = Math.max(midnight, midnight + Math.floor((earliest - midnight) / hourMs) * hourMs);
  const to = midnight + Math.ceil((now - midnight + 1) / hourMs) * hourMs;
  const place = (at: number) => ((Math.min(to, Math.max(from, at)) - from) / (to - from)) * 100;
  const segment = (start: number, end: number, state: SegmentState): TimelineSegment => ({ state, left: place(start), width: Math.max(0.4, place(end) - place(start)) });

  const rows = new Map<string, TimelineRow>();
  const rowFor = (agent: string, project: string, group: TimelineRow["group"]) => {
    const key = `${agent}:${project}`;
    const found = rows.get(key);
    if (found) {
      if (order.indexOf(group) < order.indexOf(found.group)) Object.assign(found, { group, label: t(labels[group]) });
      return found;
    }
    const row: TimelineRow = { key, project, agent: agentNames[agent] ?? agent, group, label: t(labels[group]), segments: [] };
    rows.set(key, row);
    return row;
  };

  for (const turn of turns) {
    const failed = turn.checks.some((check) => check.passed === false);
    rowFor(turn.agent, turn.project, "past").segments.push(segment(Date.parse(turn.startedAt), Date.parse(turn.endedAt), failed ? "failed" : "done"));
  }
  for (const item of items) {
    const row = rowFor(item.agent, item.project, item.group);
    if (live.includes(item)) row.segments.push(segment(Date.parse(item.since ?? ""), now, item.group === "needsYou" ? "waiting" : "running"));
  }

  const count = Math.round((to - from) / hourMs);
  const step = Math.max(1, Math.ceil(count / 8));
  const hours = Array.from({ length: Math.floor(count / step) + 1 }, (_, index) => {
    const at = from + index * step * hourMs;
    return { label: `${String(new Date(at).getHours()).padStart(2, "0")}:00`, left: place(at) };
  }).filter((hour) => hour.left < 97);
  return { hours, now: place(now), rows: [...rows.values()].sort((left, right) => order.indexOf(left.group) - order.indexOf(right.group)) };
}
