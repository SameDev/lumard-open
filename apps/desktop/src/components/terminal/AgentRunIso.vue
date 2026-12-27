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
  const minX = Math.min(...bounds.map((item) => item.minX)) - 40;
  const maxX = Math.max(...bounds.map((item) => item.maxX)) + 40;
  const minY = Math.min(...bounds.map((item) => item.minY)) - 10;
  const maxY = Math.max(...bounds.map((item) => item.maxY)) + 44;
  return { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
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
      <b>Linha de pensamento</b>
      <span>{{ run.project }} · {{ stamp }} · {{ run.stateReason }}</span>
    </figcaption>
    <svg :viewBox="`${box.x} ${box.y} ${box.width} ${box.height}`" role="img" :aria-label="`${run.agent}: ${stateText[run.state]}`">
      <line v-for="edge in edges" :key="edge.key" class="edge" :class="{ pulse: edge.active }" :x1="edge.x1" :y1="edge.y1" :x2="edge.x2" :y2="edge.y2" />
      <g v-for="(node, index) in nodes" :key="node.key" class="cube" :class="node.mode" :style="{ animationDelay: `${index * 120}ms` }">
        <polygon class="face-left" :points="node.faces.left" />
        <polygon class="face-right" :points="node.faces.right" />
        <polygon class="face-top" :points="node.faces.top" />
      </g>
      <g class="labels">
        <text v-for="node in nodes" :key="node.key" :x="node.faces.center.x" :y="node.faces.bounds.maxY + 14" text-anchor="middle">
          <tspan class="label-title" :x="node.faces.center.x">{{ node.label }}</tspan>
          <tspan class="label-sub" :x="node.faces.center.x" dy="12">{{ node.sub.length > 24 ? `${node.sub.slice(0, 23)}…` : node.sub }}</tspan>
        </text>
      </g>
    </svg>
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
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.1em;
}

figcaption b {
  text-transform: uppercase;
}

figcaption span {
  color: var(--text-faint);
  letter-spacing: 0;
}

svg {
  width: 100%;
  max-width: 520px;
  max-height: 220px;
  margin-top: 4px;
  overflow: visible;
}

.cube { animation: iso-in 0.45s cubic-bezier(0.2, 0.8, 0.2, 1) backwards; }
.cube.burning { animation: iso-in 0.45s cubic-bezier(0.2, 0.8, 0.2, 1) backwards, iso-bob 2.2s ease-in-out 0.6s infinite; filter: drop-shadow(0 0 8px rgba(219, 88, 42, 0.45)); }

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

.label-title {
  fill: var(--text);
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.12em;
  text-transform: uppercase;
}

.label-sub {
  fill: var(--text-faint);
  font-family: var(--font-mono);
  font-size: 10px;
}

@keyframes iso-in {
  from { opacity: 0; transform: translateY(10px); }
}

@keyframes iso-bob {
  50% { transform: translateY(-3px); }
}

@keyframes iso-flow {
  to { stroke-dashoffset: -12; }
}

@media (prefers-reduced-motion: reduce) {
  .edge.pulse, .cube, .cube.burning { animation: none; }
}
</style>
