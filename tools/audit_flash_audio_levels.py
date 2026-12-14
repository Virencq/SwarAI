"""Compare the digital signal levels of exact Flash WAVs and offline phone copies."""

import argparse
import io
import json
import math
from pathlib import Path
import struct
import subprocess
import wave

from pack_flash_listening import digest, phone_audio, read_manifest


def wave_levels(data):
    with wave.open(io.BytesIO(data), "rb") as wav:
        if wav.getnchannels() != 1 or wav.getsampwidth() != 2:
            raise ValueError("Expected mono 16-bit PCM")
        frames = wav.getnframes()
        rate = wav.getframerate()
        pcm = wav.readframes(frames)
    if not frames or len(pcm) != frames * 2:
        raise ValueError("Missing or incomplete PCM data")
    peak = squares = full_scale = 0
    for (sample,) in struct.iter_unpack("<h", pcm):
        peak = max(peak, abs(sample))
        squares += sample * sample
        full_scale += sample in (-32768, 32767)

    def dbfs(amplitude):
        return round(20 * math.log10(amplitude / 32768), 2) if amplitude else None

    return {"sample_rate": rate, "frames": frames, "peak_dbfs": dbfs(peak),
            "whole_clip_rms_dbfs": dbfs(math.sqrt(squares / frames)), "full_scale_samples": full_scale}


def measure(roots):
    corpora = {}
    for root in roots:
        wavs, corpus = read_manifest(root)
        if corpus in corpora:
            raise ValueError(f"Duplicate smoke corpus: {corpus}")
        rows = []
        for name, full in wavs.items():
            telephone = phone_audio(full)
            rows.append({
                "file": name, "speech_wav_sha256": digest(full),
                "phone_copy_sha256": digest(telephone),
                "speech_wav": wave_levels(full), "phone_copy": wave_levels(telephone),
            })
        corpora[corpus] = rows
    return {
        "schema": 1,
        "statistic": "Digital peak and whole-clip RMS, including pauses; not perceived loudness.",
        "conversion": "SwarAI listening pack: 300–3400 Hz band limiting, one G.711 mu-law round trip.",
        "corpora": corpora,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="append", required=True, type=Path, help="Verified 12-WAV smoke directory; repeat for each corpus")
    parser.add_argument("--out", required=True, type=Path, help="New JSON report, no audio is copied")
    args = parser.parse_args()
    try:
        report = measure(args.smoke)
        with args.out.open("x", encoding="utf-8") as output:
            output.write(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    except (OSError, ValueError, KeyError, wave.Error, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Audio-level audit: {error}\n")


if __name__ == "__main__":
    main()
