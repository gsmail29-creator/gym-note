#!/usr/bin/env python3
"""Lightweight local Whisper transcription server for GymNote."""

import json
import os
import tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from faster_whisper import WhisperModel

MODEL_NAME = os.environ.get("WHISPER_MODEL", "base.en")
PORT = int(os.environ.get("WHISPER_PORT", "3001"))

print(f"Loading faster-whisper model '{MODEL_NAME}' (cpu, int8)...", flush=True)
MODEL = WhisperModel(MODEL_NAME, device="cpu", compute_type="int8")
print(f"Whisper server ready on http://127.0.0.1:{PORT}", flush=True)

GYM_PROMPT = (
    "Gym workout log: 135 for 8, 225 pounds for 5 reps, 60 kg 10 reps, "
    "same, repeat, set 2, done, note felt heavy, bench press, squat, deadlift."
)


def ext_for_content_type(ct: str) -> str:
    ct = (ct or "").lower()
    if "mp4" in ct or "m4a" in ct or "aac" in ct:
        return ".m4a"
    if "ogg" in ct:
        return ".ogg"
    if "wav" in ct:
        return ".wav"
    return ".webm"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        print(f"[whisper] {format % args}", flush=True)

    def do_GET(self):
        if self.path == "/health":
            body = json.dumps({"ok": True, "model": MODEL_NAME}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_error(404)

    def do_POST(self):
        if self.path != "/transcribe":
            self.send_error(404)
            return

        length = int(self.headers.get("Content-Length", "0"))
        if length <= 0 or length > 5 * 1024 * 1024:
            self.send_error(400, "Invalid audio payload size")
            return

        audio_bytes = self.rfile.read(length)
        ext = ext_for_content_type(self.headers.get("Content-Type", ""))

        tmp_path = None
        try:
            with tempfile.NamedTemporaryFile(suffix=ext, delete=False) as f:
                f.write(audio_bytes)
                tmp_path = f.name

            segments, _ = MODEL.transcribe(
                tmp_path,
                beam_size=1,
                language="en",
                vad_filter=True,
                initial_prompt=GYM_PROMPT,
            )
            text = " ".join(seg.text.strip() for seg in segments).strip()

            body = json.dumps({"text": text}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except Exception as e:
            import traceback
            traceback.print_exc()
            err = json.dumps({"error": str(e)}).encode()
            self.send_response(500)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(err)))
            self.end_headers()
            self.wfile.write(err)
        finally:
            if tmp_path and os.path.exists(tmp_path):
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", PORT), Handler)
    server.serve_forever()
