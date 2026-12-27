#!/usr/bin/env bash
# Comparação A/B de TTS: Kokoro (várias vozes/velocidades) vs Piper, mesma frase.
# Uso: scripts/tts-compare.sh [--blind] [--no-play] [--out DIR] ["frase"]
#   --blind    embaralha e toca como 1..N; o gabarito é impresso só no final
#   --no-play  só gera os WAVs
# Lê PIPER_* e KOKORO_URL do .env se existirem. Precisa de curl, jq e pw-play/paplay/ffplay.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
blind=0
play=1
out=""
text=""
while [ $# -gt 0 ]; do
  case "$1" in
    --blind) blind=1 ;;
    --no-play) play=0 ;;
    --out) out="$2"; shift ;;
    *) text="$1" ;;
  esac
  shift
done

envValue() {
  [ -f "$root/.env" ] || return 0
  grep -E "^$1=" "$root/.env" | tail -1 | cut -d= -f2- | sed -e 's/^"//' -e 's/"$//' || true
}

kokoroUrl="${KOKORO_URL:-$(envValue KOKORO_URL)}"
kokoroUrl="${kokoroUrl:-http://127.0.0.1:7350}"
piperPath="${PIPER_PATH:-$(envValue PIPER_PATH)}"
piperModel="${PIPER_MODEL_PATH:-$(envValue PIPER_MODEL_PATH)}"
piperConfig="${PIPER_MODEL_CONFIG_PATH:-$(envValue PIPER_MODEL_CONFIG_PATH)}"
noiseScale="${PIPER_NOISE_SCALE:-$(envValue PIPER_NOISE_SCALE)}"
noiseW="${PIPER_NOISE_W:-$(envValue PIPER_NOISE_W)}"
lengthScale="${PIPER_LENGTH_SCALE:-$(envValue PIPER_LENGTH_SCALE)}"
sentenceSilence="${PIPER_SENTENCE_SILENCE:-$(envValue PIPER_SENTENCE_SILENCE)}"

text="${text:-Bom dia. Você tem duas tarefas para hoje: a primeira às nove e meia e a segunda às quatorze horas. O pull request do Lumard passou no CI, mas o deploy ainda está pendente. Quer que eu abra o terminal?}"
out="${out:-$(mktemp -d "${TMPDIR:-/tmp}/lumard-tts-XXXXXX")}"
mkdir -p "$out"

player=""
for candidate in pw-play paplay; do
  command -v "$candidate" >/dev/null && { player="$candidate"; break; }
done
[ -n "$player" ] || [ "$play" -eq 0 ] || { echo "sem pw-play/paplay; use --no-play" >&2; exit 1; }

labels=()
files=()

record() {
  labels+=("$1")
  files+=("$2")
}

kokoroVariant() {
  local label="$1" voice="$2" speed="$3" file="$out/$1.wav" start end
  local body
  body="$(jq -n --arg text "$text" --arg voice "$voice" --argjson speed "$speed" '{text:$text,voice:$voice,speed:$speed}')"
  start=$(date +%s.%N)
  if curl -fsS -m 60 -H 'content-type: application/json' -d "$body" "$kokoroUrl/speak" -o "$file"; then
    end=$(date +%s.%N)
    printf '  %-28s %ss de síntese\n' "$label" "$(awk -v a="$end" -v b="$start" 'BEGIN{printf "%.1f", a-b}')"
    record "$label" "$file"
  else
    echo "  $label: falhou (Kokoro fora do ar? systemctl --user start lumard-kokoro)" >&2
  fi
}

piperVariant() {
  local label="$1" file="$out/$1.wav" start end
  start=$(date +%s.%N)
  if printf '%s' "$text" | "$piperPath" --model "$piperModel" --config "$piperConfig" --output_file "$file" \
    --noise_scale "${noiseScale:-0.85}" --noise_w "${noiseW:-1.0}" \
    --length_scale "${lengthScale:-0.95}" --sentence_silence "${sentenceSilence:-0.2}" >/dev/null 2>&1; then
    end=$(date +%s.%N)
    printf '  %-28s %ss de síntese\n' "$label" "$(awk -v a="$end" -v b="$start" 'BEGIN{printf "%.1f", a-b}')"
    record "$label" "$file"
  else
    echo "  $label: falhou (confira PIPER_* no .env)" >&2
  fi
}

echo "Saída: $out"
echo "Gerando..."
kokoroVariant kokoro-pm_alex pm_alex 1.0
kokoroVariant kokoro-pm_alex-lento pm_alex 0.9
kokoroVariant kokoro-pf_dora pf_dora 1.0
kokoroVariant kokoro-pm_santa pm_santa 1.0
kokoroVariant kokoro-blend-alex-santa "pm_alex:0.7,pm_santa:0.3" 1.0
if [ -n "$piperPath" ] && [ -x "$piperPath" ] && [ -f "$piperModel" ] && [ -f "$piperConfig" ]; then
  piperVariant piper-atual
else
  echo "  piper: pulado (PIPER_PATH/PIPER_MODEL_PATH/PIPER_MODEL_CONFIG_PATH não configurados)" >&2
fi

total=${#files[@]}
[ "$total" -gt 0 ] || { echo "nenhum áudio gerado" >&2; exit 1; }

order=()
for ((i = 0; i < total; i++)); do order+=("$i"); done
[ "$blind" -eq 1 ] && mapfile -t order < <(printf '%s\n' "${order[@]}" | shuf)

if [ "$play" -eq 1 ]; then
  echo
  echo "Tocando. Enter = próximo, r = repetir, q = sair."
  position=0
  while [ "$position" -lt "$total" ]; do
    index="${order[$position]}"
    if [ "$blind" -eq 1 ]; then name="amostra $((position + 1))/$total"; else name="${labels[$index]}"; fi
    echo "▶ $name"
    "$player" "${files[$index]}"
    read -r -p "  [Enter/r/q] " answer </dev/tty || answer=q
    case "$answer" in
      r) continue ;;
      q) break ;;
    esac
    position=$((position + 1))
  done
fi

echo
if [ "$blind" -eq 1 ]; then
  echo "Gabarito:"
  for ((position = 0; position < total; position++)); do
    echo "  $((position + 1)) = ${labels[${order[$position]}]}"
  done
else
  echo "Arquivos em $out"
fi
