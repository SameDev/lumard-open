#!/usr/bin/env bash
# Ollama com a iGPU (Vulkan) para o Lumard. Substitui o app "ollama" do
# CasaOS, que rodava só na CPU. Uso: infra/ollama/run.sh
# Modelo escolhido por benchmark (prompt real do Lumard + 46 ferramentas,
# Ryzen 5 4600G/Vega 7): qwen3.5:4b — único dos testados que chamou as
# ferramentas certas sem inventar ações e acertou data/fatos.
set -euo pipefail
export DOCKER_HOST="${DOCKER_HOST:-unix:///var/run/docker.sock}"
model="${LUMARD_OLLAMA_MODEL:-qwen3.5:4b}"

docker rm -f ollama >/dev/null 2>&1 || true
docker run -d --name ollama --restart unless-stopped \
  --device /dev/dri \
  -e OLLAMA_VULKAN=1 -e OLLAMA_IGPU_ENABLE=1 \
  -e OLLAMA_HOST=0.0.0.0:11434 \
  -e OLLAMA_CONTEXT_LENGTH=16384 \
  -e OLLAMA_KEEP_ALIVE=-1 \
  -e OLLAMA_MAX_LOADED_MODELS=1 \
  -p 11434:11434 \
  -v /DATA/AppData/ollama:/root/.ollama \
  ollama/ollama:latest >/dev/null

for _ in $(seq 1 30); do curl -sf http://127.0.0.1:11434/api/version >/dev/null && break; sleep 1; done
curl -sf http://127.0.0.1:11434/api/pull -d "{\"model\":\"$model\",\"stream\":false}" >/dev/null
echo "Ollama $(curl -s http://127.0.0.1:11434/api/version) com $model na iGPU."
echo "No .env do Lumard: OLLAMA_BASE_URL=http://127.0.0.1:11434 e OLLAMA_MODEL=$model"
