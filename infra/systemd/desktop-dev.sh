#!/usr/bin/env bash
# Desktop do Lumard em modo dev (Vite + tauri dev) para o autostart. Usa o
# Core que já roda pelo systemd em vez de subir outro (o tauri:dev normal
# também iniciaria o core-rs e brigaria pela porta 7341).
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

node_bin="$(ls -d "$HOME"/.nvm/versions/node/*/bin 2>/dev/null | sort -V | tail -1 || true)"
export PATH="${node_bin:+$node_bin:}$HOME/.cargo/bin:$HOME/.local/share/pnpm:$PATH"

for _ in $(seq 1 60); do
  curl -sf -m 1 http://127.0.0.1:7341/health >/dev/null && break
  sleep 1
done

cd "$repo/apps/desktop"
exec env WINIT_UNIX_BACKEND=x11 GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 \
  pnpm exec tauri dev --config '{"build":{"beforeDevCommand":"pnpm --filter @lumard/desktop dev"}}'
