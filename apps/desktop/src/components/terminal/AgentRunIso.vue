<script setup lang="ts">
import { computed } from "vue";
import type { AgentRun, AgentRunState } from "@lumard/contracts";
import { cubeFaces } from "../../lib/isoProject.js";

const props = defineProps<{ run: AgentRun }>();

const scale = 30;
const height = 1.1;
const spacing = 2.6;

type NodeMode = "solid" | "burning" | "hollow";

const stateText: Record<AgentRunState, string> = {
  created: "criado",
  starting: "iniciando",
  running: "rodando",
  waiting_for_input: "esperando você",
  completed: "concluído",
  failed: "falhou",
  interrupted: "interrompido",
  unknown: "estado desconhecido"
};

const agentMode = computed<NodeMode>(() => {
  if (props.run.state === "running" || props.run.state === "starting") return "burning";
  if (props.run.state === "completed" || props.run.state === "failed") return "solid";
  return "hollow";
});
const reportMode = computed<NodeMode>(() => (props.run.state === "completed" || props.run.state === "failed" ? "solid" : "hollow"));
const pulsing = computed(() => props.run.state === "running" || props.run.state === "starting");

const nodes = computed(() => [
  { key: "task", label: "tarefa", sub: props.run.task, mode: "solid" as NodeMode },
  { key: "agent", label: props.run.agent, sub: stateText[props.run.state], mode: agentMode.value },
  { key: "report", label: "relatório", sub: reportMode.value === "solid" ? "com exit code" : "aguardando exit code", mode: reportMode.value }
].map((node, index) => ({ ...node, faces: cubeFaces(index * spacing, -index * spacing, height, scale) })));

const box = computed(() => {
  const bounds = nodes.value.map((node) => node.faces.bounds);
  const first = nodes.value[0]!.faces.center.x;
  const step = nodes.value[1]!.faces.center.x - first;
  const minY = Math.min(...bounds.map((item) => item.minY)) - 10;
  const maxY = Math.max(...bounds.map((item) => item.maxY)) + 10;
  return { x: first - step / 2, y: minY, width: step * nodes.value.length, height: maxY - minY };
});

const edges = computed(() => nodes.value.slice(1).map((node, index) => {
  const from = nodes.value[index]!.faces.center;
  return { key: node.key, x1: from.x, y1: from.y, x2: node.faces.center.x, y2: node.faces.center.y, active: pulsing.value };
}));

const stamp = computed(() => new Date(props.run.startedAt).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }));
</script>

<template>
  <figure class="iso" :class="`state-${run.state}`">
    <figcaption>
      <b>Agente mais recente</b>
      <span>{{ run.project }}, {{ stamp }}. {{ run.stateReason }}</span>
    </figcaption>
    <svg :viewBox="`${box.x} ${box.y} ${box.width} ${box.height}`" role="img" :aria-label="`${run.agent}: ${stateText[run.state]}`">
      <line v-for="edge in edges" :key="edge.key" class="edge" :class="{ pulse: edge.active }" :x1="edge.x1" :y1="edge.y1" :x2="edge.x2" :y2="edge.y2" />
      <g v-for="(node, index) in nodes" :key="node.key" class="cube" :class="node.mode" :style="{ animationDelay: `${index * 120}ms` }">
        <polygon class="face-left" :points="node.faces.left" />
        <polygon class="face-right" :points="node.faces.right" />
        <polygon class="face-top" :points="node.faces.top" />
      </g>
    </svg>
    <ul>
      <li v-for="node in nodes" :key="node.key">
        <b>{{ node.label }}</b>
        <span :title="node.sub">{{ node.sub }}</span>
      </li>
    </ul>
  </figure>
</template>

<style scoped>
.iso {
  margin: 0 0 14px;
  padding: 10px 0 4px;
  border-top: 1px solid var(--hairline);
  border-bottom: 1px solid var(--hairline);
}

figcaption {
  display: flex;
  gap: 14px;
  align-items: baseline;
  color: var(--text);
}

figcaption b {
  font-size: 17px;
  font-weight: 600;
}

figcaption span {
  color: var(--text-faint);
  letter-spacing: 0;
}

svg {
  display: block;
  width: 100%;
  max-width: 520px;
  margin-top: 4px;
}

.cube { animation: iso-in 0.45s cubic-bezier(0.2, 0.8, 0.2, 1) backwards; }
.cube.burning { animation: iso-in 0.45s cubic-bezier(0.2, 0.8, 0.2, 1) backwards; }

.cube polygon {
  stroke: var(--text-dim);
  stroke-width: 1.2;
  stroke-linejoin: round;
}

.cube.solid .face-top { fill: var(--text); }
.cube.solid .face-left { fill: var(--text-dim); }
.cube.solid .face-right { fill: var(--stone); }

.cube.burning .face-top { fill: var(--accent-soft); }
.cube.burning .face-left { fill: var(--accent); }
.cube.burning .face-right { fill: var(--accent-dim); }
.cube.burning polygon { stroke: var(--accent); }

.cube.hollow polygon {
  fill: none;
  stroke: var(--stone);
  stroke-dasharray: 4 3;
}

.edge {
  stroke: var(--stone);
  stroke-width: 1.2;
  stroke-dasharray: 3 4;
}

.edge.pulse {
  stroke: var(--accent);
  stroke-dasharray: 5 7;
  animation: iso-flow 0.9s linear infinite;
}

ul {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  max-width: 520px;
  margin: 0;
  padding: 0 0 10px;
  list-style: none;
}

li {
  padding: 0 8px;
  text-align: center;
}

li b {
  display: block;
  font-weight: 600;
}

li span {
  display: -webkit-box;
  overflow: hidden;
  color: var(--text-dim);
  font-size: 14px;
  overflow-wrap: anywhere;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

@keyframes iso-in {
  from { opacity: 0; transform: translateY(10px); }
}

@keyframes iso-flow {
  to { stroke-dashoffset: -12; }
}

@media (prefers-reduced-motion: reduce) {
  .edge.pulse, .cube, .cube.burning { animation: none; }
}
</style>
