import { computed, onMounted, onUnmounted, ref } from "vue";
import { request } from "../lib/api.js";
import { useCoreEvents } from "./useCoreEvents.js";

export type HudTerminal = { id: string; kind: string; title: string; projectId: string | null; running: boolean; exitCode: number | null };

const pollMs = 3_000;
const finishedStaysMs = 90_000;

export function hudVisible(item: HudTerminal, finishedAt: Record<string, number>, dismissed: Set<string>, now: number): boolean {
  if (item.kind === "shell" || dismissed.has(item.id)) return false;
  if (item.running) return true;
  const finished = finishedAt[item.id];
  return finished !== undefined && now - finished < finishedStaysMs;
}

export function useTerminalHud(enabled: () => boolean) {
  const terminals = ref<HudTerminal[]>([]);
  const dismissed = ref(new Set<string>());
  const finishedAt = ref<Record<string, number>>({});
  const clock = ref(Date.now());
  let timer: number | undefined;
  let unsubscribe: (() => void) | undefined;

  const items = computed(() => terminals.value.filter((item) => hudVisible(item, finishedAt.value, dismissed.value, clock.value)).slice(-2));

  async function refresh() {
    clock.value = Date.now();
    if (!enabled()) { terminals.value = []; return; }
    try {
      const next = await request<HudTerminal[]>("/v1/terminals");
      for (const item of next) {
        if (!item.running && finishedAt.value[item.id] === undefined) finishedAt.value = { ...finishedAt.value, [item.id]: Date.now() };
      }
      terminals.value = next;
    } catch {
      terminals.value = [];
    }
  }

  function dismiss(id: string) {
    dismissed.value = new Set([...dismissed.value, id]);
  }

  onMounted(() => {
    void refresh();
    timer = window.setInterval(() => { if (!document.hidden) void refresh(); }, pollMs);
    unsubscribe = useCoreEvents().on((event) => {
      if (event.type === "terminal.opened" || event.type === "terminal.agent_finished" || (event.type === "tool.completed" && String(event.payload.tool ?? event.payload.toolName ?? "").startsWith("agent."))) void refresh();
    });
  });
  onUnmounted(() => {
    if (timer !== undefined) window.clearInterval(timer);
    unsubscribe?.();
  });

  return { items, dismiss, refresh };
}
