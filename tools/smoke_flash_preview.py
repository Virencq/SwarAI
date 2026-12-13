"""Smoke-test real local Flash synthesis. Start the server as in docs/FLASH_LOCAL_PREVIEW.md."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import statistics
import time
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
import wave

VOICES = (
    "f1_female_natural", "f2_female_professional",
    "m1_male_natural", "m2_male_professional",
)
LINES = {
    "hindi_in": "नमस्ते, आपका ऑर्डर कल भेजा जाएगा।",
    "english_in": "Your quotation is ready. The battery backup is included.",
    "hinglish_in": "Please dispatch से पहले battery backup check कर लीजिए।",
}

# Unique sentences prevent one voice's clip from giving away the next.
# Order corresponds to VOICES. Keep these fixed so results can be compared.
MEANING_LINES = {
    "hindi_in": (
        "केवल दो पैड रखें। नीला पैड मत हटाइए।",
        "जाँच के बाद ही डिब्बा भेजिए। पहले मत भेजिए।",
        "कुल पंद्रह हज़ार रुपये हैं, पचास हज़ार नहीं।",
        "वारंटी बारह महीने की है। बिल संभालकर रखिए।",
    ),
    "english_in": (
        "The service fee is fifteen thousand rupees, not fifty thousand.",
        "Please send the invoice after installation, not before.",
        "Use reference H four seven nine, not H seven four nine.",
        "Keep three spare handles. Do not discard the blue one.",
    ),
    "hinglish_in": (
        "Battery backup check के बाद ही dispatch करिए।",
        "सिर्फ दो spare pads भेजिए। नीला pad मत हटाइए।",
        "Service fee पंद्रह हज़ार है, पचास हज़ार नहीं।",
        "Invoice पर H four seven nine लिखिए, H seven four nine नहीं।",
    ),
}
DELIVERY_LINES = {
    "hindi_in": (
        "ढक्कन बन्द हो तो ही डिब्बा लीजिए।",
        "बिल के साथ दो अतिरिक्त तार रखिए, तीन नहीं।",
        "मशीन की जाँच से पहले बिजली मत जोड़िए।",
        "किराया बारह सौ रुपये है, बारह हज़ार नहीं।",
    ),
    "english_in": (
        "Confirm the pickup after nine, not before nine.",
        "Keep the spare red cable. Return the blue one.",
        "Use reference T six nine two, not T nine six two.",
        "The inspection fee is eighteen hundred rupees, not eight hundred.",
    ),
    "hinglish_in": (
        "अगर सील टूटी हो तो box accept मत कीजिए।",
        "पहले fitting check करिए। उसके बाद ही invoice भेजिए।",
        "Courier को सिर्फ़ तीन cartons दीजिए, चार नहीं।",
        "Service fee केवल बाईस सौ रुपये है। Delivery fee अलग है।",
    ),
}
DEFAULT_CORPUS = "comparison"
HOLDOUT_CORPUS = "meaning-v1"
DELIVERY_CORPUS = "delivery-v2"
CORPORA = (DEFAULT_CORPUS, HOLDOUT_CORPUS, DELIVERY_CORPUS)


def prompt_for(language, voice, corpus):
    if corpus == HOLDOUT_CORPUS:
        return MEANING_LINES[language][VOICES.index(voice)]
    if corpus == DELIVERY_CORPUS:
        return DELIVERY_LINES[language][VOICES.index(voice)]
    if corpus != DEFAULT_CORPUS:
        raise ValueError("Unknown listening corpus")
    return LINES[language]


MAX_RESPONSE_BYTES = 2 * 1024 * 1024


class NoRedirects(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


LOCAL_OPENER = build_opener(ProxyHandler({}), NoRedirects())


def bounded_body(response):
    body = response.read(MAX_RESPONSE_BYTES + 1)
    if len(body) > MAX_RESPONSE_BYTES:
        raise ValueError("Local server response exceeded 2 MiB")
    return body


def request(base, path, payload=None):
    data = json.dumps(payload).encode() if payload is not None else None
    headers = {"Content-Type": "application/json"} if data is not None else {}
    try:
        with LOCAL_OPENER.open(Request(base + path, data, headers), timeout=250) as response:
            return response.status, response.headers.get_content_type(), bounded_body(response)
    except HTTPError as error:
        with error:
            return error.code, error.headers.get_content_type(), bounded_body(error)


def wav_seconds(body):
    # wave reports the claimed frame count even if the response ends early.
    if len(body) < 12 or body[:4] != b"RIFF" or int.from_bytes(body[4:8], "little") + 8 != len(body):
        raise ValueError("WAV RIFF length did not match the response")
    try:
        with wave.open(io.BytesIO(body), "rb") as sound:
            if (sound.getnchannels(), sound.getsampwidth(), sound.getframerate()) != (1, 2, 24000):
                raise ValueError("Expected a 24 kHz mono 16-bit PCM WAV")
            count = sound.getnframes()
            frames = sound.readframes(count)
            if count <= 0 or len(frames) != count * 2 or not any(frames):
                raise ValueError("Expected complete non-silent PCM frames")
    except (wave.Error, EOFError) as error:
        raise ValueError("Invalid WAV payload") from error
    return count / 24000


def expect_status(actual, expected, operation):
    if actual != expected:
        raise ValueError(f"{operation}: expected HTTP {expected}, received {actual}")


def run(base, out, corpus=DEFAULT_CORPUS):
    product = "/v1/audio/speech"
    preview = f"{product}/flash-preview"
    status, content_type, data = request(base, "/health")
    expect_status(status, 200, "Health check")
    if content_type != "application/json":
        raise ValueError("Health check did not return JSON")
    health = json.loads(data)
    expected_flags = {"tts_flash_preview_configured": True, "tts_product_ready": False, "tts_configured": False}
    if not isinstance(health, dict) or any(health.get(flag) is not value for flag, value in expected_flags.items()):
        raise ValueError("Health check did not confirm preview-only TTS")
    payload = {"voice": VOICES[0], "language": "hindi_in", "text": LINES["hindi_in"]}
    expect_status(request(base, product, payload)[0], 503, "Production route")
    for label, override, expected in [
        ("Auto language", {"language": "auto"}, 400),
        ("Roman-only Hinglish", {"language": "hinglish_in", "text": "Please dispatch se pehle check kar lijiye."}, 400),
        ("Input over 300 characters", {"text": "न" * 301}, 400),
        ("Pace request", {"style": {"pace_percent": 108}}, 501),
    ]:
        expect_status(request(base, preview, {**payload, **override})[0], expected, label)

    out.mkdir(parents=True, exist_ok=False)
    samples = []
    for language in LINES:
        digests = set()
        for voice in VOICES:
            text = prompt_for(language, voice, corpus)
            started = time.monotonic()
            status, content_type, wav = request(base, preview, {"text": text, "voice": voice, "language": language})
            elapsed = time.monotonic() - started
            name = f"{language}-{voice}.wav"
            expect_status(status, 200, name)
            if content_type != "audio/wav":
                raise ValueError(f"{name}: expected audio/wav, received {content_type}")
            try:
                seconds = wav_seconds(wav)
            except ValueError as error:
                raise ValueError(f"{name}: {error}") from error
            digest = hashlib.sha256(wav).hexdigest()
            digests.add(digest)
            (out / name).write_bytes(wav)
            record = {"file": name, "sha256": digest, "duration_s": round(seconds, 3),
                      "request_s": round(elapsed, 3), "rtf": round(elapsed / seconds, 3)}
            if corpus != DEFAULT_CORPUS:
                record["corpus"] = corpus
            samples.append(record)
            print(record, flush=True)
        # Different waveforms do not prove perceptually distinct voices.
        if len(digests) != len(VOICES):
            raise ValueError(f"{language}: at least two voices returned identical WAVs")
    # Keep the pack builder's schema stable. The manifest is a success marker
    # and must not exist if any response fails validation.
    (out / "report.json").write_text(json.dumps(samples, indent=2) + "\n", encoding="utf-8")
    print(f"First successful request observed: {samples[0]['request_s']:.3f} s. "
          f"Next 11 median: {statistics.median(row['request_s'] for row in samples[1:]):.3f} s.")
    print("Timings are for complete WAVs, not first audio. Restart the server before testing a cold load.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787, help="Local server port")
    parser.add_argument("--out", type=Path, required=True, help="New output directory")
    parser.add_argument("--corpus", choices=CORPORA, default=DEFAULT_CORPUS,
                        help="Use different prompts in each set with meaning-v1")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    try:
        run(f"http://127.0.0.1:{args.port}", args.out, args.corpus)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Flash smoke test failed: {error}\n")


if __name__ == "__main__":
    main()
