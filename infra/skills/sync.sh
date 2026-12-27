#!/usr/bin/env bash
# Baixa as skills do Matt Pocock (MIT) no commit fixado em mattpocock.pin.
# Nada atualiza sozinho: para subir de versão, troque o hash do .pin, revise
# o diff do repositório e rode este script de novo.
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
pin="$(tr -d '[:space:]' < "$repo_dir/infra/skills/mattpocock.pin")"
data_dir="${LUMARD_DATA_DIR:-$HOME/.local/share/lumard}"
data_dir="${data_dir/#\~/$HOME}"
target="${LUMARD_SKILLS_DIR:-$data_dir/skills}/mattpocock"

if [[ ! "$pin" =~ ^[0-9a-f]{40}$ ]]; then
  echo "mattpocock.pin precisa conter um hash de commit completo (40 caracteres)." >&2
  exit 1
fi

mkdir -p "$(dirname "$target")"
if [ ! -d "$target/.git" ]; then
  git clone --quiet --no-checkout https://github.com/mattpocock/skills "$target"
fi
git -C "$target" fetch --quiet origin "$pin"
git -C "$target" checkout --quiet --detach "$pin"

head="$(git -C "$target" rev-parse HEAD)"
if [ "$head" != "$pin" ]; then
  echo "O checkout não bateu com o hash fixado ($head)." >&2
  exit 1
fi
count="$(find "$target/skills/engineering" "$target/skills/productivity" -name SKILL.md | wc -l)"
echo "Skills do Matt Pocock em $target (commit ${pin:0:7}, $count skills padrão)."
