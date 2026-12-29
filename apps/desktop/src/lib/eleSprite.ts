import type { EleMood } from "./voiceStage.js";
import type { Gaze } from "./ele.js";

export type ElePose = "calm" | "waiting" | "working" | "thinking" | "happy" | "error" | "sleeping" | "speaking";
export interface EleLayer { fill: "ink" | "body" | "tail"; path: string }

type Row = [y: number, ...spans: number[]];
type Eyes = "open" | "up" | "down" | "smile" | "sad" | "closed";
type Tail = "high" | "highAlt" | "middle" | "low";

interface Pose {
  tail: Tail[];
  eyes: Eyes;
  ear?: "up" | "droopy";
  hop?: boolean;
  walk?: boolean;
  tilt?: boolean;
  lying?: boolean;
  talk?: boolean;
}

const poses: Record<ElePose, Pose> = {
  calm: { tail: ["middle"], eyes: "open" },
  waiting: { tail: ["high", "highAlt"], eyes: "open", ear: "up", hop: true },
  working: { tail: ["middle", "high"], eyes: "down", walk: true },
  thinking: { tail: ["middle", "middle", "low", "low"], eyes: "up", tilt: true },
  speaking: { tail: ["middle", "high"], eyes: "open", talk: true },
  happy: { tail: ["high", "middle"], eyes: "smile", ear: "up", hop: true },
  error: { tail: ["low"], eyes: "sad", ear: "droopy" },
  sleeping: { tail: ["low"], eyes: "closed", ear: "droopy", lying: true }
};

const tails: Record<Tail, Array<[number, number]>> = {
  high: [[20, 14], [21, 12], [22, 10], [23, 8]],
  highAlt: [[20, 14], [20, 12], [21, 10], [21, 8]],
  middle: [[20, 15], [21, 14], [22, 12], [23, 10]],
  low: [[20, 17], [21, 18], [23, 18]]
};

const bodyRows: Row[] = [[13, 6, 18], [14, 5, 20], [15, 5, 21], [16, 5, 21], [17, 5, 21], [18, 5, 21], [19, 5, 21], [20, 6, 20]];
const headRows: Row[] = [[7, 3, 15], [8, 2, 16], [9, 1, 17], [10, 1, 17], [11, 1, 17], [12, 1, 17], [13, 1, 17], [14, 1, 17], [15, 2, 16], [16, 4, 14]];
const leftEar: Row[] = [[3, 4, 4], [4, 3, 5], [5, 3, 6], [6, 3, 7]];
const rightEar: Row[] = [[3, 14, 14], [4, 13, 15], [5, 12, 15], [6, 11, 15]];
const foldedRightEar: Row[] = [[6, 12, 16], [7, 13, 18], [8, 14, 19], [9, 15, 19], [10, 16, 19], [11, 17, 18]];
const foldedLeftEar: Row[] = [[6, 2, 6], [7, 0, 5], [8, -1, 4], [9, -1, 3], [10, -1, 2], [11, 0, 1]];
const legSpans: Array<[number, number]> = [[6, 8], [10, 12], [14, 16], [18, 20]];

export function elePose(mood: EleMood): ElePose {
  switch (mood) {
    case "alert":
    case "listening":
      return "waiting";
    case "working":
      return "working";
    case "thinking":
    case "responding":
      return "thinking";
    case "speaking":
      return "speaking";
    case "happy":
      return "happy";
    case "error":
      return "error";
    case "offline":
    case "muted":
    case "sleeping":
      return "sleeping";
    default:
      return "calm";
  }
}

export function eleLayers(name: ElePose, tick: number, gaze: Gaze, dark: boolean): EleLayer[] {
  const pose = poses[name];
  const cells = new Map<string, EleLayer["fill"]>();
  const put = (x: number, y: number, fill: EleLayer["fill"]) => { cells.set(`${x},${y}`, fill); };
  const lift = pose.hop && tick % 8 < 2 ? 1 : 0;
  const bodyShift = (pose.lying ? 3 : 0) - lift;
  const headShift = (pose.lying ? 5 : 0) + (pose.tilt && tick % 8 < 4 ? 1 : 0) - lift;

  const shape = (rows: Row[], shiftY: number) => {
    const inside = new Set<string>();
    for (const [y, ...spans] of rows) {
      for (let index = 0; index + 1 < spans.length; index += 2) {
        for (let x = spans[index] ?? 0; x <= (spans[index + 1] ?? 0); x++) inside.add(`${x},${y + shiftY}`);
      }
    }
    for (const key of inside) {
      const [x = 0, y = 0] = key.split(",").map(Number);
      const edge = [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx = 0, dy = 0]) => !inside.has(`${x + dx},${y + dy}`));
      put(x, y, edge ? "ink" : "body");
    }
  };

  const tail = tails[pose.tail[tick % pose.tail.length] ?? "middle"];
  for (const [x, y] of tail) for (let dx = -1; dx < 4; dx++) for (let dy = -1; dy < 3; dy++) put(x + dx, y + dy + bodyShift, "ink");
  const paintTail = (blocks: Array<[number, number]>) => {
    for (const [x, y] of blocks) for (let dx = 0; dx < 3; dx++) for (let dy = 0; dy < 2; dy++) put(x + dx, y + dy + bodyShift, "tail");
  };
  paintTail(tail);

  const legs: Row[] = pose.lying ? [] : [21, 22, 23].map((y, row): Row => {
    const step = pose.walk && row === 2 ? tick % 2 : -1;
    return [y, ...legSpans.filter((_, index) => step < 0 || index % 2 === step).flat()];
  });
  shape([...bodyRows, ...legs], bodyShift);

  if (dark) {
    paintTail(tail.slice(0, 1));
    for (const [key, fill] of cells) {
      if (!pose.lying && fill === "ink" && Number(key.split(",")[1]) >= 21 - lift) cells.set(key, "body");
    }
    if (pose.lying) for (let x = 6; x < 21; x++) put(x, 23, "body");
  }

  const ears = [...(pose.ear === "droopy" ? [] : leftEar), ...(pose.ear === "up" ? rightEar : [])];
  const head = new Map<number, number[]>(headRows.map(([y, ...spans]) => [y, spans]));
  for (const [y, ...spans] of ears) head.set(y, [...(head.get(y) ?? []), ...spans]);
  shape([...head].map(([y, spans]): Row => [y, ...spans]), headShift);
  if (pose.ear !== "up") shape(foldedRightEar, headShift);
  if (pose.ear === "droopy") shape(foldedLeftEar, headShift);

  const face = (x: number, y: number, width = 1, height = 1, fill: EleLayer["fill"] = "ink") => {
    for (let dx = 0; dx < width; dx++) for (let dy = 0; dy < height; dy++) put(x + dx, y + dy + headShift, fill);
  };
  const eyes: Eyes = pose.eyes === "open" && tick % 23 === 22 ? "closed" : pose.eyes;
  if (eyes === "closed") {
    face(4, 12, 3);
    face(11, 12, 3);
  } else if (eyes === "smile") {
    for (const x of [4, 11]) { face(x, 12); face(x + 1, 11); face(x + 2, 12); }
  } else if (eyes === "sad") {
    face(5, 11, 1, 2); face(12, 11, 1, 2); face(4, 14); face(13, 14);
  } else {
    const lookX = eyes === "open" ? Math.round(gaze.x) : 0;
    const lookY = eyes === "up" ? -1 : eyes === "down" ? 1 : 0;
    face(5 + lookX, 10 + lookY, 1, 3);
    face(12 + lookX, 10 + lookY, 1, 3);
  }

  if (eyes === "smile") {
    face(7, 13, 4, 2);
    face(8, 14, 2, 1, "tail");
  } else if (eyes === "sad") {
    face(7, 14); face(8, 13, 2); face(10, 14);
  } else if (name === "thinking") {
    face(8, 13, 2);
  } else if (pose.talk && tick % 2 === 0) {
    face(7, 13, 4, 2);
  } else {
    face(6, 13); face(7, 14); face(8, 13, 2); face(10, 14); face(11, 13);
  }

  const paths: Record<EleLayer["fill"], string> = { ink: "", body: "", tail: "" };
  for (const [key, fill] of cells) {
    const [x, y] = key.split(",");
    paths[fill] += `M${x} ${y}h1v1h-1z`;
  }
  return (["ink", "body", "tail"] as const).map((fill) => ({ fill, path: paths[fill] }));
}
