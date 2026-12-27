<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { terminalClipboardKeyHandler } from "../lib/clipboard.js";

const props = defineProps<{ coreUrl: string; token: string; terminalId: string; title: string }>();
const emit = defineEmits<{ dismiss: []; openInTerminal: [] }>();

const host = ref<HTMLElement | null>(null);
const status = ref("Conectando…");

let terminal: Terminal | undefined;
let socket: WebSocket | undefined;
let resizeObserver: ResizeObserver | undefined;

function sendControl(message: Record<string, unknown>) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message));
}

onMounted(async () => {
  if (!host.value) return;
  const instance = new Terminal({
    cursorBlink: true,
    fontFamily: "'Space Mono', 'SFMono-Regular', Consolas, monospace",
    fontSize: 12,
    scrollback: 2_000,
    theme: { background: "#07080a", foreground: "#e7e2d9", cursor: "#db582a", selectionBackground: "#3a2313" }
  });
  const fit = new FitAddon();
  instance.loadAddon(fit);
  instance.attachCustomKeyEventHandler(terminalClipboardKeyHandler(instance));
  instance.open(host.value);
  terminal = instance;
  await nextTick();
  fit.fit();
  const connection = new WebSocket(`${props.coreUrl.replace(/^http/, "ws")}/v1/terminals/${encodeURIComponent(props.terminalId)}/stream`, [`lumard-token.${props.token}`]);
  socket = connection;
  connection.onopen = () => { status.value = "Ao vivo"; fit.fit(); sendControl({ type: "resize", cols: instance.cols, rows: instance.rows }); };
  connection.onclose = () => { status.value = "Encerrado"; };
  connection.onerror = () => { status.value = "Falha na conexão"; };
  connection.onmessage = (event) => {
    const message = JSON.parse(event.data) as { type?: string; data?: string; message?: string };
    if (message.type === "output" && typeof message.data === "string") instance.write(message.data);
    if (message.type === "error") instance.write(`\r\n\x1b[31m${message.message ?? "Erro no terminal."}\x1b[0m\r\n`);
  };
  instance.onData((data) => sendControl({ type: "input", data }));
  resizeObserver = new ResizeObserver(() => { fit.fit(); sendControl({ type: "resize", cols: instance.cols, rows: instance.rows }); });
  resizeObserver.observe(host.value);
});

onUnmounted(() => {
  resizeObserver?.disconnect();
  socket?.close();
  terminal?.dispose();
});
</script>

<template>
  <section class="live-terminal" aria-label="Terminal ao vivo">
    <header>
      <span><i class="fa-solid fa-terminal" /> {{ title }}</span>
      <span class="live-terminal-status" :class="{ live: status === 'Ao vivo' }"><i class="fa-solid fa-circle" /> {{ status }}</span>
      <button type="button" class="icon-button" title="Abrir na página Terminal" aria-label="Abrir na página Terminal" @click="emit('openInTerminal')"><i class="fa-solid fa-up-right-from-square" /></button>
      <button type="button" class="icon-button" title="Ocultar (o terminal continua rodando)" aria-label="Ocultar terminal" @click="emit('dismiss')"><i class="fa-solid fa-xmark" /></button>
    </header>
    <div ref="host" class="live-terminal-host" />
  </section>
</template>

<style scoped>
.live-terminal { margin: 14px 0; overflow: hidden; border: 1px solid var(--hairline); border-radius: var(--r-sm); background: var(--bg); }
.live-terminal header { display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-bottom: 1px solid var(--hairline); color: var(--text-dim); font-family: var(--font-mono); font-size: 10px; }
.live-terminal header > span:first-child { flex: 1; }
.live-terminal-status { color: var(--text-faint); }
.live-terminal-status.live { color: var(--ok); }
.live-terminal-status i { font-size: 6px; }
.live-terminal-host { height: min(46vh, 420px); min-height: 240px; padding: 10px; }
.live-terminal-host :deep(.xterm) { height: 100%; }
</style>
