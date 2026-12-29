import io
import json
import os
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import soundfile
from supertonic import TTS

HOST = "127.0.0.1"
PORT = int(os.environ.get("SUPERTONIC_PORT", "7351"))
DEFAULT_VOICE = os.environ.get("SUPERTONIC_VOICE", "M5")
BASE_SPEED = float(os.environ.get("SUPERTONIC_SPEED", "1.25"))
SILENCE = float(os.environ.get("SUPERTONIC_SILENCE", "0.15"))
STEPS = int(os.environ.get("SUPERTONIC_STEPS", "8"))
DEFAULT_LANG = "pt"
MAX_TEXT = 4000

RESPELLINGS = [
    (re.compile(r"\bpull requests?\b", re.IGNORECASE), "pul riquést"),
    (re.compile(r"\bCI\b"), "cê-i"),
    (re.compile(r"\bdeploy\b", re.IGNORECASE), "dipló"),
]

tts = TTS(auto_download=True)
styles = {name: tts.get_voice_style(name) for name in tts.voice_style_names}
tts.synthesize("Olá.", voice_style=styles[DEFAULT_VOICE], total_steps=STEPS, speed=BASE_SPEED, lang=DEFAULT_LANG)


def respell(text):
    for pattern, spoken in RESPELLINGS:
        text = pattern.sub(spoken, text)
    return text


def resolve_voice(spec):
    # a voz do Core pode vir de KOKORO_VOICE (ex.: "pm_alex"), que não existe aqui
    return styles.get(spec) or styles[DEFAULT_VOICE]


def synthesize(text, voice, speed, lang):
    samples, _ = tts.synthesize(
        respell(text) if lang == "pt" else text,
        voice_style=resolve_voice(voice),
        total_steps=STEPS,
        speed=BASE_SPEED * speed,
        silence_duration=SILENCE,
        lang=lang,
    )
    buffer = io.BytesIO()
    soundfile.write(buffer, samples.squeeze(), tts.sample_rate, format="WAV", subtype="PCM_16")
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
            return self.reply(200, json.dumps(sorted(styles)).encode())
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
            speed = float(payload.get("speed") or 1.0)
            # o Core manda "pt-br" ou "en-us"; aqui o código é só o idioma
            lang = str(payload.get("lang") or DEFAULT_LANG).split("-")[0]
            self.reply(200, synthesize(text, voice, speed, lang), "audio/wav")
        except Exception as failure:
            print(f"falha na síntese: {failure}", file=sys.stderr, flush=True)
            self.reply(500, b'{"error":"falha na sintese"}')

    def log_message(self, *_):
        pass


if __name__ == "__main__":
    print(f"supertonic pronto em http://{HOST}:{PORT} voz={DEFAULT_VOICE}", flush=True)
    ThreadingHTTPServer((HOST, PORT), Handler).serve_forever()
