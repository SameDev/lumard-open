import { computed, onMounted, onUnmounted, ref } from "vue";
import { agentSessionsResponseSchema, type AgentSession, type TerminalDescriptor } from "@lumard/contracts";
import { request, token } from "../lib/api.js";
import { buildMission, missionSummary } from "../lib/mission.js";
import { useAgentRuns } from "./useAgentRuns.js";

const pollMs = 3_000;

const sessions = ref<AgentSession[]>([]);
const terminals = ref<TerminalDescriptor[]>([]);
const now = ref(Date.now());
const loaded = ref(false);
const error = ref("");
let subscribers = 0;
let timer: number | undefined;

async function refreshSessions(localControl: boolean) {
  if (!token.value) return;
  try {
    sessions.value = agentSessionsResponseSchema.parse(await request<unknown>("/v1/agent-sessions")).sessions;
    error.value = "";
  } catch (cause) {
    sessions.value = [];
    error.value = cause instanceof Error ? cause.message : "Não foi possível ler os agentes da máquina.";
  }
  terminals.value = localControl ? await request<TerminalDescriptor[]>("/v1/terminals").catch(() => []) : [];
  now.value = Date.now();
  loaded.value = true;
}

export function useMission(localControl: () => boolean) {
  const { runs, refresh: refreshRuns } = useAgentRuns();
  const mission = computed(() => buildMission(runs.value, sessions.value, terminals.value, now.value));
  const summary = computed(() => missionSummary(mission.value));

  async function refresh() {
    await Promise.all([refreshSessions(localControl()), refreshRuns()]);
  }

  onMounted(() => {
    subscribers += 1;
    if (subscribers > 1) return;
    void refreshSessions(localControl());
    timer = window.setInterval(() => { if (!document.hidden) void refreshSessions(localControl()); }, pollMs);
  });
  onUnmounted(() => {
    subscribers -= 1;
    if (subscribers > 0 || timer === undefined) return;
    window.clearInterval(timer);
    timer = undefined;
  });

  return { mission, summary, now, loaded, error, refresh };
}
