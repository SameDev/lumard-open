<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { cube, octahedron, perspective, rotate } from "../lib/wire.js";

const props = withDefaults(defineProps<{ shape?: "cube" | "octahedron"; size?: number }>(), { shape: "cube", size: 96 });

const canvas = ref<HTMLCanvasElement | null>(null);
let frame = 0;
let started = 0;

function draw(now: number) {
  const element = canvas.value;
  const context = element?.getContext("2d");
  if (!element || !context) return;
  if (document.hidden) {
    frame = requestAnimationFrame(draw);
    return;
  }
  const seconds = (now - started) / 1000;
  const model = props.shape === "cube" ? cube : octahedron;
  const dimension = props.size;
  const ratio = window.devicePixelRatio || 1;
  if (element.width !== dimension * ratio) {
    element.width = dimension * ratio;
    element.height = dimension * ratio;
  }
  context.setTransform(ratio, 0, 0, ratio, dimension * ratio / 2, dimension * ratio / 2);
  context.clearRect(-dimension / 2, -dimension / 2, dimension, dimension);
  const style = getComputedStyle(element);
  const points = model.vertices.map((vertex) => perspective(rotate(vertex, seconds * 0.5 + 0.5, seconds * 0.8), dimension * 0.2));
  context.lineWidth = 1.2;
  context.lineCap = "round";
  context.strokeStyle = style.getPropertyValue("--text-dim").trim() || "#aaa39f";
  for (const [from, to] of model.edges) {
    const a = points[from]!;
    const b = points[to]!;
    context.globalAlpha = 0.35 + 0.65 * ((a.depth + b.depth + 4) / 8);
    context.beginPath();
    context.moveTo(a.x, a.y);
    context.lineTo(b.x, b.y);
    context.stroke();
  }
  context.globalAlpha = 1;
  context.fillStyle = style.getPropertyValue("--accent").trim() || "#db582a";
  const lead = points[0]!;
  context.beginPath();
  context.arc(lead.x, lead.y, 2.2, 0, Math.PI * 2);
  context.fill();
  frame = requestAnimationFrame(draw);
}

onMounted(() => {
  started = performance.now();
  frame = requestAnimationFrame(draw);
});
onUnmounted(() => cancelAnimationFrame(frame));
</script>

<template>
  <canvas ref="canvas" class="wire-shape" :style="{ width: `${size}px`, height: `${size}px` }" aria-hidden="true" />
</template>

<style scoped>
.wire-shape {
  display: block;
}
</style>
