#!/usr/bin/env bash
# Prepara o Kokoro (TTS local): ambiente Python isolado + modelo e vozes (~340 MB).
# Uso: infra/kokoro/setup.sh   (precisa de uv e curl)
set -euo pipefail

dir="${KOKORO_DIR:-$HOME/.local/share/kokoro}"
base="https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0"

mkdir -p "$dir"
cd "$dir"
[ -d .venv ] || uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python kokoro-onnx soundfile numpy
[ -f kokoro-v1.0.onnx ] || curl -fL --retry 2 -o kokoro-v1.0.onnx "$base/kokoro-v1.0.onnx"
[ -f voices-v1.0.bin ] || curl -fL --retry 2 -o voices-v1.0.bin "$base/voices-v1.0.bin"
echo "Kokoro pronto em $dir. Ative com TTS_ENGINE=kokoro no .env e: systemctl --user enable --now lumard-kokoro"
