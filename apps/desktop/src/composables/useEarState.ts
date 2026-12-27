import { ref } from "vue";
import { voicePanelSchema, voiceStateSchema, type LumardEvent, type VoicePanel, type VoiceState } from "@lumard/contracts";
import { coreUrl, token } from "../lib/api.js";

// The launcher runs in its own webview and must not wake the domain
// handlers hanging off useCoreEvents (confirmations, sessions…), so it keeps
// a dedicated socket that only listens for lumard-ear's voice.state.
export function parseEarState(event: LumardEvent): VoiceState | null {
  if (event.type !== "voice.state") return null;
  const parsed = voiceStateSchema.safeParse(event.payload.state);
  return parsed.success ? parsed.data : null;
}

export function parseEarLevel(event: LumardEvent): number | null {
  if (event.type !== "voice.level") return null;
  const level = event.payload.level;
  return typeof level === "number" && Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : null;
}

export function parseEarPanel(event: LumardEvent): VoicePanel | null {
  if (event.type !== "voice.panel") return null;
  const parsed = voicePanelSchema.safeParse(event.payload);
  return parsed.success ? parsed.data : null;
}

export const levelHistorySize = 56;

export function pushLevel(history: number[], level: number): number[] {
  return [...history, level].slice(-levelHistorySize);
}

export function parseEarCaption(event: LumardEvent): string | null {
  if (event.type !== "voice.state") return null;
  const caption = event.payload.caption;
  return typeof caption === "string" && caption.trim() ? caption.trim() : null;
}

export function parseEarFollowUp(event: LumardEvent): boolean | null {
  if (event.type !== "voice.state") return null;
  return event.payload.state === "listening" && event.payload.followUp === true;
}

const captionLingerMs = 8000;
const panelLingerMs = 30000;

export function useEarState() {
  const earState = ref<VoiceState>("idle");
  const followUp = ref(false);
  const caption = ref("");
  const levels = ref<number[]>([]);
  const panel = ref<VoicePanel | null>(null);
  // When the ear last reported in (it heartbeats every 20 s) and a clock to
  // compare against, so the UI can tell "quiet" from "not running".
  const lastSeen = ref(0);
  const clock = ref(Date.now());
  let clockTimer: number | undefined;
  let captionTimer: number | undefined;
  let panelTimer: number | undefined;

  function showCaption(text: string) {
    caption.value = text;
    if (captionTimer !== undefined) window.clearTimeout(captionTimer);
    captionTimer = window.setTimeout(() => { caption.value = ""; captionTimer = undefined; }, captionLingerMs);
  }
  function showPanel(next: VoicePanel) {
    panel.value = next;
    if (panelTimer !== undefined) window.clearTimeout(panelTimer);
    panelTimer = window.setTimeout(() => { panel.value = null; panelTimer = undefined; }, panelLingerMs);
  }
  let socket: WebSocket | null = null;
  let reconnectTimer: number | undefined;
  let stopped = false;

  function connect() {
    stopped = false;
    // Assume the ear is up until it misses its heartbeat window, so a fresh
    // window doesn't flash "offline" for the first 20 s.
    if (!lastSeen.value) lastSeen.value = Date.now();
    if (clockTimer === undefined) clockTimer = window.setInterval(() => { clock.value = Date.now(); }, 5000);
    if (!token.value) return;
    socket?.close();
    socket = new WebSocket(coreUrl.replace(/^http/, "ws") + "/v1/events", [`lumard-token.${token.value}`]);
    socket.onmessage = (raw: MessageEvent<string>) => {
      const event = JSON.parse(raw.data) as LumardEvent;
      const state = parseEarState(event);
      if (state) {
        if (state !== earState.value) levels.value = [];
        earState.value = state;
        followUp.value = parseEarFollowUp(event) ?? false;
        lastSeen.value = Date.now();
      }
      const level = parseEarLevel(event);
      if (level !== null) levels.value = pushLevel(levels.value, level);
      const text = parseEarCaption(event);
      if (text) showCaption(text);
      const nextPanel = parseEarPanel(event);
      if (nextPanel) showPanel(nextPanel);
    };
    socket.onclose = () => {
      earState.value = "idle";
      followUp.value = false;
      if (stopped || reconnectTimer !== undefined) return;
      reconnectTimer = window.setTimeout(() => { reconnectTimer = undefined; connect(); }, 3000);
    };
  }

  function disconnect() {
    stopped = true;
    if (clockTimer !== undefined) window.clearInterval(clockTimer);
    clockTimer = undefined;
    if (captionTimer !== undefined) window.clearTimeout(captionTimer);
    if (panelTimer !== undefined) window.clearTimeout(panelTimer);
    if (reconnectTimer !== undefined) window.clearTimeout(reconnectTimer);
    reconnectTimer = undefined;
    socket?.close();
    socket = null;
  }

  return { earState, followUp, caption, levels, panel, lastSeen, clock, connect, disconnect };
}
