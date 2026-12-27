<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { approach, cubeFaces, cubePose, edgeJitter, enaPalette, type CubePoseNumbers } from "../../lib/enaCube.js";
import { cube, lerp, orbit, perspective, rotate } from "../../lib/wire.js";
import type { EnaMood } from "../../lib/voiceStage.js";

const props = withDefaults(defineProps<{ mood: EnaMood; level?: number; size?: number }>(), { level: 0, size: 56 });

const canvas = ref<HTMLCanvasElement | null>(null);
const target = computed(() => cubePose(props.mood));
let frame = 0;
let last = 0;
let seconds = 0;
let clock = 0;
let kick = 0;
let tiltX = 0;
let tiltY = 0;
let targetTiltX = 0;
let targetTiltY = 0;
let current: CubePoseNumbers = { ...target.value };

watch(() => props.mood, () => { kick = 1; });

function onPointer(event: PointerEvent) {
  targetTiltY = (event.clientX / window.innerWidth - 0.5) * 0.9;
  targetTiltX = (event.clientY / window.innerHeight - 0.5) * 0.9;
}

function draw(now: number) {
  frame = requestAnimationFrame(draw);
  const element = canvas.value;
  const context = element?.getContext("2d");
  if (!element || !context || document.hidden) {
    last = now;
    return;
  }
  const delta = Math.min(0.05, (now - last) / 1000 || 0.016);
  last = now;
  clock += delta;
  current = approach(current, target.value, 0.07);
  seconds += delta * current.speed;
  kick = Math.max(0, kick - delta * 2.8);
  tiltX = lerp(tiltX, targetTiltX, 0.05);
  tiltY = lerp(tiltY, targetTiltY, 0.05);

  const dimension = props.size;
  const ratio = window.devicePixelRatio || 1;
  if (element.width !== dimension * ratio) {
    element.width = dimension * ratio;
    element.height = dimension * ratio;
  }
  context.setTransform(ratio, 0, 0, ratio, (dimension * ratio) / 2, (dimension * ratio) / 2);
  context.clearRect(-dimension / 2, -dimension / 2, dimension, dimension);
  const style = getComputedStyle(element);
  const dim = style.getPropertyValue("--text-dim").trim() || "#aaa39f";
  const tints = { dim, accent: style.getPropertyValue("--accent").trim() || "#db582a", ok: style.getPropertyValue("--ok").trim() || "#5fae6b", warn: style.getPropertyValue("--warn").trim() || "#e0a63a", danger: style.getPropertyValue("--danger").trim() || "#d9503f" };
  const fire = tints[target.value.tint];
  const live = target.value.tint !== "dim";
  const voice = props.mood === "speaking" || props.mood === "listening" ? Math.min(1, props.level) : 0;

  const scale = dimension * 0.2 * (1 + Math.sin(clock * 2) * 0.03 + kick * 0.2 + voice * 0.25);
  const angleX = seconds * 0.7 + 0.5 + tiltX;
  const angleY = seconds + tiltY;
  const pointsOf = (factor: number, extraX: number, extraY: number) =>
    cube.vertices.map((vertex) => perspective(rotate(vertex, angleX + extraX, angleY + extraY), scale * factor));
  const outer = pointsOf(1, 0, 0);

  context.globalAlpha = current.alpha;
  context.lineCap = "round";
  context.lineJoin = "round";
  const shell = [...cubeFaces]
    .map((face) => ({ face, depth: face.reduce((sum, vertex) => sum + outer[vertex]!.depth, 0) / face.length }))
    .sort((a, b) => a.depth - b.depth);
  shell.forEach(({ face, depth }, order) => {
    context.globalAlpha = current.alpha * (0.05 + 0.1 * (order / (shell.length - 1)) + voice * 0.08) * (depth > 0 ? 1 : 0.6);
    context.fillStyle = enaPalette.blue;
    context.beginPath();
    face.forEach((vertex, index) => (index ? context.lineTo(outer[vertex]!.x, outer[vertex]!.y) : context.moveTo(outer[vertex]!.x, outer[vertex]!.y)));
    context.closePath();
    context.fill();
  });
  const tick = Math.floor(clock * 11);
  const travelling = Math.floor(seconds * 3) % cube.edges.length;
  cube.edges.forEach(([from, to], index) => {
    const a = outer[from]!;
    const b = outer[to]!;
    const push = current.fracture * 0.28 * (0.4 + edgeJitter(index, 0));
    const midX = (a.x + b.x) / 2;
    const midY = (a.y + b.y) / 2;
    const dx = midX * push;
    const dy = midY * push;
    const flicker = current.fracture > 0.4 && edgeJitter(index, tick) > 0.72 ? 0.25 : 1;
    const lit = current.travel > 0.5 && index === travelling;
    context.globalAlpha = current.alpha * flicker * (0.35 + 0.65 * ((a.depth + b.depth + 4) / 8));
    context.strokeStyle = lit || current.fracture > 0.4 ? fire : dim;
    context.lineWidth = lit ? 2 : 1.2;
    context.setLineDash(current.fracture > 0.4 || props.mood === "offline" || props.mood === "muted" ? [3, 3] : []);
    context.beginPath();
    context.moveTo(a.x + dx, a.y + dy);
    context.lineTo(b.x + dx, b.y + dy);
    context.stroke();
  });
  context.setLineDash([]);

  if (current.inner > 0.05) {
    const inner = pointsOf(0.5, seconds * 0.3, -seconds * 0.6);
    context.globalAlpha = 0.55 * current.inner * current.alpha;
    context.strokeStyle = fire;
    context.lineWidth = 1;
    for (const [from, to] of cube.edges) {
      context.beginPath();
      context.moveTo(inner[from]!.x, inner[from]!.y);
      context.lineTo(inner[to]!.x, inner[to]!.y);
      context.stroke();
    }
  }

  if (current.ring > 0.05) {
    const phase = (clock * (props.mood === "alert" ? 0.9 : 0.7) + voice * 0.3) % 1;
    context.globalAlpha = (1 - phase) * 0.7 * current.ring * current.alpha;
    context.strokeStyle = fire;
    context.lineWidth = 1.2;
    context.beginPath();
    context.arc(0, 0, dimension * (0.22 + phase * 0.26), 0, Math.PI * 2);
    context.stroke();
  }

  context.globalAlpha = current.alpha;
  context.fillStyle = live || kick > 0.05 ? enaPalette.yellow : dim;
  const lead = outer[0]!;
  context.beginPath();
  context.arc(lead.x, lead.y, 2 + (live ? 1.2 : 0) + kick * 2.2, 0, Math.PI * 2);
  context.fill();

  if (current.orbiters > 0.05) {
    const count = Math.round(current.orbiters);
    for (let index = 0; index < count; index += 1) {
      const body = perspective(rotate(orbit(clock, index, count, 1.9), 0.4, 0), scale);
      context.fillStyle = index === 0 ? fire : dim;
      context.beginPath();
      context.arc(body.x, body.y, 2, 0, Math.PI * 2);
      context.fill();
    }
  }
  context.globalAlpha = 1;
}

onMounted(() => {
  last = performance.now();
  window.addEventListener("pointermove", onPointer, { passive: true });
  frame = requestAnimationFrame(draw);
});
onUnmounted(() => {
  cancelAnimationFrame(frame);
  window.removeEventListener("pointermove", onPointer);
});
</script>

<template>
  <canvas ref="canvas" class="ena-cube" :class="`cube-${mood}`" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" />
</template>

<style scoped>
.ena-cube { display: block; flex: 0 0 auto; animation: cube-float 4.2s ease-in-out infinite; }
.cube-happy { animation: cube-hop 0.5s ease-out 2; }
.cube-error { animation: cube-shake 0.4s linear 2; }
.cube-sleeping, .cube-muted, .cube-offline { animation: none; }
@keyframes cube-float { 50% { translate: 0 -6%; } }
@keyframes cube-hop { 40% { translate: 0 -14%; } }
@keyframes cube-shake { 25% { translate: -4% 0; } 75% { translate: 4% 0; } }
@media (prefers-reduced-motion: reduce) { .ena-cube { animation: none !important; } }
</style>
