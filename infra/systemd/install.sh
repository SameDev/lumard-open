#!/usr/bin/env bash
# Instala o Lumard como serviços do usuário: o Core sobe com o login e volta
# sozinho se cair; o ouvido (lumard-ear) entra junto quando a wake word já
# foi treinada. Uso: infra/systemd/install.sh [--desktop | --desktop-dev] [--routines]
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
data_dir="${LUMARD_DATA_DIR:-$HOME/.local/share/lumard}"
data_dir="${data_dir/#\~/$HOME}"

if ss -ltn 2>/dev/null | grep -q '127.0.0.1:7341' && ! systemctl --user is-active --quiet lumard-core; then
  echo "Já tem um Core rodando na porta 7341 (provavelmente pnpm dev / tauri:dev). Pare ele antes de instalar." >&2
  exit 1
fi

echo "Compilando Core e ouvido em release…"
cargo build --release --manifest-path "$repo/apps/core-rs/Cargo.toml"
cargo build --release --manifest-path "$repo/apps/ear-rs/Cargo.toml"

mkdir -p "$units"
for unit in lumard-core.service lumard-ear.service; do
  sed "s#@REPO@#$repo#g" "$repo/infra/systemd/$unit" > "$units/$unit"
done
if [ -x "$HOME/.local/share/kokoro/.venv/bin/python" ]; then
  sed "s#@REPO@#$repo#g" "$repo/infra/systemd/lumard-kokoro.service" > "$units/lumard-kokoro.service"
fi
if [ -x "$HOME/.local/share/supertonic/.venv/bin/python" ]; then
  sed "s#@REPO@#$repo#g" "$repo/infra/systemd/lumard-supertonic.service" > "$units/lumard-supertonic.service"
fi
systemctl --user daemon-reload
systemctl --user enable --now lumard-core.service
for tts in lumard-kokoro lumard-supertonic; do
  if [ -f "$units/$tts.service" ]; then
    systemctl --user enable --now "$tts.service"
  fi
done

if [ -f "$data_dir/wakeword-lumard.rpw" ]; then
  systemctl --user enable --now lumard-ear.service
else
  systemctl --user enable lumard-ear.service
  echo
  echo "Falta treinar a wake word. Rode:"
  echo "  $repo/apps/ear-rs/target/release/lumard-ear train"
  echo "e depois: systemctl --user start lumard-ear"
fi

want_desktop=false
want_desktop_dev=false
want_routines=false
for arg in "$@"; do
  case "$arg" in
    --desktop) want_desktop=true ;;
    --desktop-dev) want_desktop_dev=true ;;
    --routines) want_routines=true ;;
  esac
done

if $want_routines; then
  token="$(cat "$data_dir/auth.token")"
  for _ in $(seq 1 30); do curl -sf -m 1 http://127.0.0.1:7341/health >/dev/null && break; sleep 1; done
  existing="$(curl -sf -H "Authorization: Bearer $token" http://127.0.0.1:7341/v1/routines)"
  python3 - "$repo/infra/systemd/routines.json" "$existing" <<'PY' | while IFS= read -r body; do
import json, sys
routines = json.load(open(sys.argv[1]))
existing = {routine["name"] for routine in json.loads(sys.argv[2])}
for routine in routines:
    if routine["name"] not in existing:
        print(json.dumps(routine, ensure_ascii=False))
PY
    curl -sf -X POST -H "Authorization: Bearer $token" -H "content-type: application/json" \
      --data "$body" http://127.0.0.1:7341/v1/routines >/dev/null \
      && echo "Rotina criada: $(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["name"])' "$body")"
  done
fi

if $want_desktop_dev; then
  sed "s#@REPO@#$repo#g" "$repo/infra/systemd/lumard-desktop-dev.service" > "$units/lumard-desktop-dev.service"
  systemctl --user daemon-reload
  systemctl --user enable lumard-desktop-dev.service
  echo "Desktop (modo dev) habilitado no login: systemctl --user start lumard-desktop-dev para abrir agora."
fi

if $want_desktop; then
  desktop_bin="$repo/apps/desktop/src-tauri/target/release/lumard-desktop"
  if [ -x "$desktop_bin" ]; then
    mkdir -p "$HOME/.config/autostart"
    cat > "$HOME/.config/autostart/lumard.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Lumard
Exec=env WEBKIT_DISABLE_DMABUF_RENDERER=1 $desktop_bin --hidden
X-GNOME-Autostart-enabled=true
DESKTOP
    echo "Desktop no autostart (só launcher + tray)."
  else
    echo "Desktop release não encontrado em $desktop_bin; rode 'pnpm --filter @lumard/desktop tauri build' antes." >&2
  fi
fi

mkdir -p "$HOME/.local/share/applications"
cp "$repo/infra/systemd/lumard-falar.desktop" "$HOME/.local/share/applications/lumard-falar.desktop"
cp "$repo/infra/systemd/lumard-abrir.desktop" "$HOME/.local/share/applications/lumard-abrir.desktop"
echo "Atalho de teclado para falar: Configurações do Sistema > Atalhos > Adicionar aplicativo > \"Lumard: falar\"."

echo
echo "Pronto. Logs: journalctl --user -u lumard-core -u lumard-ear -f"
echo "Mutar/desmutar o microfone: systemctl --user kill -s USR1 lumard-ear"
