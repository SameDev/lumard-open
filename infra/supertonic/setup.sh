#!/usr/bin/env bash
# Prepara o Supertonic 3 (TTS local, ONNX em CPU): ambiente Python isolado; o modelo (~400 MB) baixa no primeiro uso.
# Uso: infra/supertonic/setup.sh   (precisa de uv)
set -euo pipefail

dir="${SUPERTONIC_DIR:-$HOME/.local/share/supertonic}"

mkdir -p "$dir"
cd "$dir"
[ -d .venv ] || uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python supertonic soundfile
.venv/bin/python -I -c "from supertonic import TTS; TTS(auto_download=True)"
echo "Supertonic pronto em $dir. Ative com KOKORO_URL=http://127.0.0.1:7351, TTS_ENGINE=kokoro e KOKORO_SPEED=1.0 no .env e: systemctl --user enable --now lumard-supertonic"
