import { onMounted, onUnmounted, ref } from "vue";
import { agentRunsResponseSchema, type AgentRun } from "@lumard/contracts";
import { request } from "../lib/api.js";

const pollMs = 4000;

const runs = ref<AgentRun[]>([]);
const availableAgents = ref<Record<string, boolean>>({});
let subscribers = 0;
let timer: number | undefined;

async function refresh() {
  try {
    const response = agentRunsResponseSchema.parse(await request<unknown>("/v1/agent-runs"));
    runs.value = response.runs;
    availableAgents.value = response.availableAgents;
  } catch {
    runs.value = [];
  }
}

export function useAgentRuns() {
  onMounted(() => {
    subscribers += 1;
    if (subscribers > 1) return;
    void refresh();
    timer = window.setInterval(() => { if (!document.hidden) void refresh(); }, pollMs);
  });
  onUnmounted(() => {
    subscribers -= 1;
    if (subscribers > 0 || timer === undefined) return;
    window.clearInterval(timer);
    timer = undefined;
  });

  return { runs, availableAgents, refresh };
}
