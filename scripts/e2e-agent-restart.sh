#!/usr/bin/env bash
# Sobe um Core isolado (porta, HOME, banco e socket tmux próprios) como unidade
# systemd transitória com KillMode=process, abre um agente de mentira, reinicia
# a unidade e confere que o mesmo terminal continua vivo. Depois delega um run
# isolado e confere o fluxo de aprovação (trecho lido, destrutivo, resposta).
# Não toca no serviço real.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
binary="${LUMARD_CORE_BIN:-$repo/apps/core-rs/target/debug/lumard-core}"
port="${E2E_PORT:-17342}"
socket="lumard-e2e-$$"
unit="lumard-e2e-$$"
sandbox="$(mktemp -d)"
base="http://127.0.0.1:$port"
auth=(-H "authorization: Bearer e2etoken" -H "content-type: application/json")

cleanup() {
  systemctl --user stop "$unit.service" >/dev/null 2>&1 || true
  tmux -L "$socket" kill-server >/dev/null 2>&1 || true
  rm -rf "$sandbox"
}
trap cleanup EXIT

[ -x "$binary" ] || { echo "falta compilar o core: $binary" >&2; exit 2; }

mkdir -p "$sandbox/home/.local/bin" "$sandbox/home/proj" "$sandbox/data" "$sandbox/run"
cat > "$sandbox/home/.local/bin/claude" <<'AGENT'
#!/bin/sh
echo "agente-falso pid $$"
case "$*" in
  *Tarefa*)
    printf 'Bash command\n\n  rm -rf build\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No, and tell Claude what to do differently (esc)\n'
    ;;
esac
while read -r line; do echo "eco: $line"; done
AGENT
chmod +x "$sandbox/home/.local/bin/claude"
git -C "$sandbox/home/proj" init -q -b main
git -C "$sandbox/home/proj" -c user.name=t -c user.email=t@t commit -q --allow-empty -m base

systemd-run --user --quiet --unit "$unit" -p "KillMode=${E2E_KILLMODE:-process}" -p Restart=no \
  --working-directory "$sandbox" \
  -E PATH=/usr/bin:/bin -E HOME="$sandbox/home" -E XDG_RUNTIME_DIR="$sandbox/run" \
  -E LUMARD_PORT="$port" -E LUMARD_AUTH_TOKEN=e2etoken -E LUMARD_DATA_DIR="$sandbox/data" \
  -E DATABASE_URL="file:$sandbox/data/lumard.db" -E LUMARD_PROACTIVE=false \
  -E LUMARD_TMUX_SOCKET="$socket" "$binary"

wait_up() {
  for _ in $(seq 1 60); do curl -sf "$base/health" >/dev/null && return 0; sleep 0.5; done
  echo "o core não subiu" >&2; exit 1
}
wait_up

curl -sf -X PATCH "$base/v1/settings" "${auth[@]}" \
  -d '{"defaultMode":"auto","voiceReplies":false,"localControl":true,"systemNotifications":false}' >/dev/null
project=$(curl -sf -X POST "$base/v1/projects" "${auth[@]}" \
  -d "{\"slug\":\"proj\",\"name\":\"Proj\",\"path\":\"$sandbox/home/proj\"}" | jq -r .id)
terminal=$(curl -sf -X POST "$base/v1/terminals" "${auth[@]}" \
  -d "{\"kind\":\"claude\",\"projectId\":\"$project\"}" | jq -r .id)
tmux -L "$socket" has-session -t "lumard-$terminal"
echo "agente aberto: $terminal"

systemctl --user restart "$unit.service"
wait_up

tmux -L "$socket" has-session -t "lumard-$terminal" || { echo "FALHA: a sessão tmux morreu com o restart" >&2; exit 1; }
running=$(curl -sf "$base/v1/terminals" "${auth[@]}" | jq -r --arg id "$terminal" '.[] | select(.id==$id) | .running')
[ "$running" = "true" ] || { echo "FALHA: o terminal não voltou como em execução ($running)" >&2; exit 1; }
echo "ok: o terminal $terminal sobreviveu ao restart da unidade"

echo "--- fluxo de delegação"
run=$(curl -sf -X POST "$base/v1/agent-runs" "${auth[@]}" \
  -d '{"project":"proj","agent":"claude","objective":"limpar o build","isolated":true}')
echo "$run" | jq -e '.isolated == true' >/dev/null || { echo "FALHA: run não ficou isolado: $run" >&2; exit 1; }
run_id=$(echo "$run" | jq -r .fullId)
worktree=$(echo "$run" | jq -r .worktreePath)
[ -d "$worktree" ] || { echo "FALHA: sem worktree em $worktree" >&2; exit 1; }

excerpt=""
for _ in $(seq 1 40); do
  runs=$(curl -sf "$base/v1/agent-runs" "${auth[@]}")
  hint=$(echo "$runs" | jq -r --arg id "$run_id" '.runs[] | select(.fullId==$id) | .inputHint // ""')
  if [ "$hint" = "permission" ]; then
    excerpt=$(echo "$runs" | jq -r --arg id "$run_id" '.runs[] | select(.fullId==$id) | .promptExcerpt')
    destructive=$(echo "$runs" | jq -r --arg id "$run_id" '.runs[] | select(.fullId==$id) | .destructivePrompt')
    break
  fi
  sleep 1
done
[ -n "$excerpt" ] || { echo "FALHA: o pedido de permissão não foi detectado" >&2; exit 1; }
[ "$destructive" = "true" ] || { echo "FALHA: rm -rf não foi marcado como destrutivo" >&2; exit 1; }
echo "pedido detectado e marcado como destrutivo"

answer() { curl -s -o /tmp/e2e-answer.$$ -w '%{http_code}' -X POST "$base/v1/agent-runs/$run_id/answer" "${auth[@]}" -d "$1"; }
body() { jq -n --arg seen "$excerpt" "$1"; }

code=$(answer "$(body '{choice:"approve", seen:"outra coisa"}')")
[ "$code" = "409" ] || { echo "FALHA: seen errado devia dar 409, deu $code" >&2; exit 1; }
code=$(answer "$(body '{choice:"approve", seen:$seen}')")
[ "$code" = "400" ] || { echo "FALHA: destrutivo sem palavra devia dar 400, deu $code" >&2; exit 1; }
code=$(answer "$(body '{choice:"approve", seen:$seen, confirmText:"aprovar"}')")
[ "$code" = "200" ] || { echo "FALHA: aprovação devia dar 200, deu $code: $(cat /tmp/e2e-answer.$$)" >&2; exit 1; }
rm -f /tmp/e2e-answer.$$

for _ in $(seq 1 20); do
  tail=$(curl -sf "$base/v1/agent-runs/$run_id/report" "${auth[@]}" | jq -r .terminalTail)
  case "$tail" in *"eco:"*) echo "ok: a aprovação chegou ao agente"; exit 0;; esac
  sleep 0.5
done
echo "FALHA: o agente não recebeu a resposta" >&2
exit 1
