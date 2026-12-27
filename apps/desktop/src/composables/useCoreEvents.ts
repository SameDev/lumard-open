import { ref } from "vue";
import type { LumardEvent } from "@lumard/contracts";
import { coreUrl, token } from "../lib/api.js";

type EventHandler = (event: LumardEvent) => void;

// Module-singleton: only one /v1/events WebSocket should ever be open, same
// pattern as lib/confirm.ts / lib/pageError.ts / lib/activity.ts. Domain
// composables subscribe via `on()` instead of each owning their own socket
// or reaching into App.vue's connection — this is the single point every
// other domain's WS-driven behavior (Confirmations, Settings/Ollama, Voice,
// Sessions, Terminal) hangs off of as each gets extracted.
let socket: WebSocket | null = null;
const handlers = new Set<EventHandler>();
export const connected = ref(false);

let reconnectTimer: number | undefined;

function scheduleReconnect() {
  if (reconnectTimer !== undefined) return;
  reconnectTimer = window.setTimeout(() => {
    reconnectTimer = undefined;
    if (!connected.value) connect();
  }, 2000);
}

function connect() {
  if (reconnectTimer !== undefined) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = undefined;
  }
  socket?.close();
  const wsUrl = coreUrl.replace(/^http/, "ws") + "/v1/events";
  socket = new WebSocket(wsUrl, [`lumard-token.${token.value}`]);
  socket.onopen = () => {
    connected.value = true;
    if (reconnectTimer !== undefined) {
      window.clearTimeout(reconnectTimer);
      reconnectTimer = undefined;
    }
  };
  socket.onclose = () => {
    connected.value = false;
    scheduleReconnect();
  };
  socket.onerror = () => {
    connected.value = false;
    scheduleReconnect();
  };
  socket.onmessage = (raw: MessageEvent<string>) => {
    const event = JSON.parse(raw.data) as LumardEvent;
    for (const handler of handlers) handler(event);
  };
}

function disconnect() {
  if (reconnectTimer !== undefined) {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = undefined;
  }
  socket?.close();
}

function on(handler: EventHandler): () => void {
  handlers.add(handler);
  return () => handlers.delete(handler);
}

export function useCoreEvents() {
  return { connect, disconnect, connected, on };
}
