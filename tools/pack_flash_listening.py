"""Create a blinded, offline browser listening sheet from the Flash smoke WAVs."""

import argparse
import base64
import hashlib
import io
import json
from pathlib import Path
import random
import subprocess
import wave

from smoke_flash_preview import (
    CORPORA, DEFAULT_CORPUS, LINES, VOICES, pcm_has_variation, prompt_for, wav_seconds,
)

TEMPLATE = """<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; media-src data:;">
<title>SwarAI listening check</title>
<style>
  * { box-sizing:border-box; }
  body { color:#172620; background:#f5f6f1; margin:auto; padding:1rem; max-width:700px; font:1rem/1.45 system-ui,sans-serif; }
  h1,h2 { line-height:1.15; }
  section { background:white; border:1px solid #d9e0d9; border-radius:.7rem; padding:1rem; margin:1rem 0; }
  fieldset { margin:0 0 1rem; border:1px solid #d9e0d9; border-radius:.5rem; min-width:0; }
  textarea, audio { width:100%; }
  textarea, select, button { font:inherit; }
  textarea { min-height:3.2rem; }
  label { display:block; margin:.4rem 0; }
  button { background:#183d31; color:white; border:0; border-radius:.5rem; padding:.7rem 1rem; cursor:pointer; }
  small { display:block; }
</style>
<main>
<h1>SwarAI listening check</h1>
<p>Play each phone-quality clip through to the end at its normal speed. Before looking up any answer, write what you heard in either script. Note any words you’re unsure of. Rate how natural the delivery sounds for an Indian listener.</p>
<p>__CORPUS_GUIDE__ No results are submitted automatically.</p>
<form id="review">
__GROUPS__
<p id="playback-progress">Clips finished: 0 of 12</p>
<button type="submit">Download listening results</button>
<p id="status" role="status"></p>
</form>
</main>
<script>
const players = Array.from(document.querySelectorAll('audio'));
const finished = new Set();
const progress = document.getElementById('playback-progress');
const status = document.getElementById('status');
for (const player of players) {
  player.addEventListener('play', () => {
    for (const other of players) if (other !== player) other.pause();
  });
  player.addEventListener('ended', () => {
    // 'ended' also fires after seeking into the last few seconds.
    // Count playback coverage, allowing 50 ms for browser timing granularity.
    let covered = 0;
    for (let i = 0; i < player.played.length; i++) {
      covered += player.played.end(i) - player.played.start(i);
    }
    const duration = player.duration;
    if (!Number.isFinite(duration) || duration <= 0 || covered <= 0 || duration - covered > 0.05) {
      if (!finished.has(player)) {
        status.textContent = 'Replay ' + player.getAttribute('aria-label') + ' from start to finish.';
      }
      return;
    }
    finished.add(player);
    progress.textContent = 'Clips finished: ' + finished.size + ' of ' + players.length;
  });
}
document.getElementById('review').addEventListener('submit', event => {
  event.preventDefault();
  const unfinished = players.find(player => !finished.has(player));
  if (unfinished) {
    status.textContent = 'Play ' + unfinished.getAttribute('aria-label') + ' from start to finish before downloading results.';
    return;
  }
  const form = new FormData(event.currentTarget);
  const responses = Array.from(document.querySelectorAll('fieldset[data-clip]'), el => {
    const id = el.dataset.clip;
    return {id, heard: form.get(id+'-heard').trim(), naturalness: Number(form.get(id+'-naturalness'))};
  });
  const sets = Array.from(document.querySelectorAll('section[data-set]'), el => {
    const id = el.dataset.set;
    return {id, distinct: form.get(id+'-distinct'), notes: form.get(id+'-notes').trim()};
  });
  if (responses.some(row => !row.heard)) {
    status.textContent = 'Write what you heard for each clip, or enter “unclear”.';
    return;
  }
  const payload = {schema:1, pack: '__PACK__', responses, sets};
  const blob = new Blob([JSON.stringify(payload, null, 2)+'\\n'], {type:'application/json'});
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = 'swarai-listening-results.json';
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 3000);
  status.textContent = 'Results downloaded. Share the JSON with the person running this test.';
});
</script>
</html>
"""


def digest(wav):
    return hashlib.sha256(wav).hexdigest()


def read_manifest(root):
    expected = {f"{lang}-{voice}.wav" for lang in LINES for voice in VOICES}
    report = json.loads((root / "report.json").read_text(encoding="utf-8"))
    if len(report) != len(expected) or {row["file"] for row in report} != expected:
        raise ValueError("Run the Flash smoke test to generate the exact 12 samples.")
    corpus = report[0].get("corpus", DEFAULT_CORPUS)
    if corpus not in CORPORA or any(row.get("corpus", DEFAULT_CORPUS) != corpus for row in report):
        raise ValueError("The smoke report contains mixed or unknown listening corpora")
    validated = {}
    for row in report:
        name = row["file"]
        path = root / name
        with path.open("rb") as file:
            wav_bytes = file.read(512 * 1024 + 1)
        if len(wav_bytes) > 512 * 1024 or digest(wav_bytes) != row["sha256"]:
            raise ValueError(f"Wrong WAV size or digest: {name}")
        try:
            wav_seconds(wav_bytes)
        except ValueError as error:
            raise ValueError(f"{name} is not suitable for listening: {error}") from error
        validated[name] = wav_bytes
    return validated, corpus


def phone_audio(source_wav, *, faster=False):
    # One mu-law encode/decode pass; PCM WAV improves playback compatibility
    # but does not undo telephone band limiting or codec distortion.
    filters = ("atempo=1.08," if faster else "") + "highpass=f=300,lowpass=f=3400"
    ulaw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-i", "pipe:0", "-ar", "8000", "-ac", "1",
        "-af", filters, "-c:a", "pcm_mulaw", "-f", "mulaw", "-",
    ], input=source_wav)
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-f", "mulaw", "-ar", "8000", "-ac", "1", "-i", "-",
        "-c:a", "pcm_s16le", "-f", "s16le", "-",
    ], input=ulaw)
    if not raw or len(raw) % 2:
        raise ValueError("Phone conversion produced empty or incomplete PCM")
    if not pcm_has_variation(raw):
        raise ValueError("Phone conversion produced no varying PCM samples")
    output = io.BytesIO()
    with wave.open(output, "wb") as wav:
        wav.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        wav.writeframes(raw)
    return output.getvalue()


def render(source, output, rng):
    source_wavs, corpus = read_manifest(source)
    languages = list(LINES)
    rng.shuffle(languages)
    cards, key = [], []
    phone_hashes = {}
    options = '<option value="">Choose a rating</option>' + "".join(
        f'<option value="{n}">{n} · {label}</option>' for n, label in enumerate(
            ("Very unnatural", "Unnatural", "Acceptable", "Natural", "Very natural"), 1
        )
    )
    for set_id, lang in zip("ABC", languages, strict=True):
        group = [f'<section data-set="{set_id}"><h2>Set {set_id}</h2>']
        voices = list(VOICES)
        rng.shuffle(voices)
        for number, voice in enumerate(voices, 1):
            cid = f"{set_id}{number}"
            name = f"{lang}-{voice}.wav"
            # Convert the exact bytes that passed the manifest and WAV checks.
            source_wav = source_wavs[name]
            phone = phone_audio(source_wav)
            phone_hash = digest(phone)
            if phone_hash in phone_hashes:
                raise ValueError(f"{phone_hashes[phone_hash]} and {name} returned identical phone audio")
            phone_hashes[phone_hash] = name
            audio = base64.b64encode(phone).decode("ascii")
            group.append(f"""<fieldset data-clip="{cid}">
<legend>Clip {cid}</legend>
<audio controls preload="none" aria-label="Clip {cid}" src="data:audio/wav;base64,{audio}"></audio>
<label for="{cid}-heard">What did you hear?</label>
<textarea id="{cid}-heard" name="{cid}-heard" maxlength="700" required></textarea>
<label for="{cid}-naturalness">Naturalness</label>
<select id="{cid}-naturalness" name="{cid}-naturalness" required>{options}</select>
</fieldset>""")
            entry = {"id": cid, "voice": voice, "language": lang, "expected": prompt_for(lang, voice, corpus),
                     "source_sha256": digest(source_wav), "phone_pcm_sha256": phone_hash}
            if corpus != DEFAULT_CORPUS:
                entry["corpus"] = corpus
            key.append(entry)
        group.append(f"""<label for="{set_id}-distinct">Do the four voices sound distinct?</label>
<select id="{set_id}-distinct" name="{set_id}-distinct" required>
<option value="">Choose an answer</option><option value="yes">Yes</option>
<option value="similar">Some sound alike</option><option value="unsure">Unsure</option>
</select>
<label for="{set_id}-notes">Notes (e.g. similar clips, accent or pacing)</label>
<textarea id="{set_id}-notes" name="{set_id}-notes" maxlength="1000"></textarea>
</section>""")
        cards.extend(group)
    pack = digest(json.dumps(key, sort_keys=True, ensure_ascii=False).encode("utf-8"))
    output.mkdir(parents=True, exist_ok=False)
    guide = (
        "The four voices in each set read different lines. Write down each instruction before playing "
        "the next clip. Pay attention to quantities, reference codes and words like before, after or not."
        if corpus != DEFAULT_CORPUS else
        "All four samples in a set use the same script, with voice order shuffled. "
        "Compare the clips and flag any voices that sound like the same person."
    )
    page = (TEMPLATE.replace("__CORPUS_GUIDE__", guide)
            .replace("__GROUPS__", "\n".join(cards)).replace("__PACK__", pack))
    (output / "listen.html").write_text(page, encoding="utf-8")
    (output / "key.json").write_text(json.dumps(
        {"schema": 1, "pack": pack, "clips": key}, ensure_ascii=False, indent=2,
    ) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", type=Path, required=True, help="Flash smoke output with report.json")
    parser.add_argument("--out", type=Path, required=True, help="New review directory")
    args = parser.parse_args()
    render(args.smoke, args.out, random.SystemRandom())


if __name__ == "__main__":
    main()
