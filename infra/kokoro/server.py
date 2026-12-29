import io
import json
import os
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy
import soundfile
from kokoro_onnx import Kokoro

MODEL = os.environ.get("KOKORO_MODEL_PATH", os.path.expanduser("~/.local/share/kokoro/kokoro-v1.0.onnx"))
VOICES = os.environ.get("KOKORO_VOICES_PATH", os.path.expanduser("~/.local/share/kokoro/voices-v1.0.bin"))
HOST = "127.0.0.1"
PORT = int(os.environ.get("KOKORO_PORT", "7350"))
DEFAULT_VOICE = os.environ.get("KOKORO_VOICE", "pm_alex")
DEFAULT_SPEED = float(os.environ.get("KOKORO_SPEED", "1.0"))
DEFAULT_LANG = "pt-br"
MAX_TEXT = 4000

kokoro = Kokoro(MODEL, VOICES)


def resolve_voice(spec):
    # "pm_alex" or a blend such as "pm_alex:0.7,pm_santa:0.3"
    if ":" not in spec and "," not in spec:
        return spec
    parts = [part.split(":") for part in spec.split(",")]
    weights = [float(part[1]) if len(part) > 1 else 1.0 for part in parts]
    total = sum(weights)
    return sum(kokoro.get_voice_style(part[0].strip()) * (weight / total) for part, weight in zip(parts, weights))


def synthesize(text, voice, speed, lang):
    samples, rate = kokoro.create(text, voice=resolve_voice(voice), speed=speed, lang=lang)
    buffer = io.BytesIO()
    soundfile.write(buffer, samples, rate, format="WAV", subtype="PCM_16")
    return buffer.getvalue()


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, body=b"", content_type="application/json"):
        self.send_response(status)
        self.send_header("content-type", content_type)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/health":
            return self.reply(200, json.dumps({"ok": True, "voice": DEFAULT_VOICE}).encode())
        if self.path == "/voices":
            return self.reply(200, json.dumps(sorted(kokoro.get_voices())).encode())
        self.reply(404)

    def do_POST(self):
        if self.path != "/speak":
            return self.reply(404)
        try:
            length = int(self.headers.get("content-length", "0"))
            payload = json.loads(self.rfile.read(min(length, 64_000)) or b"{}")
            text = str(payload.get("text", "")).strip()[:MAX_TEXT]
            if not text:
                return self.reply(400, b'{"error":"text vazio"}')
            voice = str(payload.get("voice") or DEFAULT_VOICE)
            speed = float(payload.get("speed") or DEFAULT_SPEED)
            lang = str(payload.get("lang") or DEFAULT_LANG)
            self.reply(200, synthesize(text, voice, speed, lang), "audio/wav")
        except Exception as failure:
            print(f"falha na síntese: {failure}", file=sys.stderr, flush=True)
            self.reply(500, b'{"error":"falha na sintese"}')

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    print(f"kokoro pronto em http://{HOST}:{PORT} voz={DEFAULT_VOICE}", flush=True)
    ThreadingHTTPServer((HOST, PORT), Handler).serve_forever()
