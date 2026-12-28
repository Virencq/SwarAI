"""Make a private offline test of same-gender voice identity across languages."""
import argparse
import base64
import io
import json
import math
from pathlib import Path
import random
import struct
import wave

from pack_flash_listening import digest, phone_audio, read_manifest

LEVEL_MATCH_METHOD = "active-rms-20ms-relative-gate-attenuation-only"
from smoke_flash_preview import DEFAULT_CORPUS, VOICES

# The two references use the same sentence; the target says a different
# sentence in a different language. No voice can be picked by words alone.
LANGUAGE_PAIRS = (
    ("hindi_in", "english_in"),
    ("english_in", "hinglish_in"),
    ("hinglish_in", "hindi_in"),
    ("hindi_in", "english_in"),
)

FULL_LANGUAGE_PAIRS = LANGUAGE_PAIRS[:3]

PAGE = """<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; media-src data:;">
<title>SwarAI voice matching</title>
<style>
body{max-width:42rem;margin:auto;padding:1rem;font:1rem/1.45 system-ui,sans-serif;color:#172620;background:#f7f7f3}
fieldset{margin:1rem 0;padding:1rem;border-radius:.65rem;border:1px solid #ccd4ce;background:#fff;min-width:0}
label{display:block;margin:.55rem 0}
audio{display:block;width:100%}
button,select{font:inherit}button{padding:.6rem .85rem}
</style>
<main>
<h1>Do these voices sound like the same person?</h1>
<p>For each round, listen to all three clips through the end before downloading your answers. A and B say the same line. X says something different. Pick the reference that sounds like the speaker in X, or choose Unsure. Listen for the voice, not the words. No answers are sent anywhere.</p>
<form id="review">
__TRIALS__
<button>Download voice matches</button>
<p id="status" role="status"></p>
</form>
</main>
<script>
const players = [...document.querySelectorAll('audio')];
const finished = new Set();
const status = document.getElementById('status');
for (const player of players) {
  player.onplay = () => players.filter(other => other !== player).forEach(other => other.pause());
  player.addEventListener('ended', () => {
    // Seeking to the end also fires 'ended'. Count the recorded playback
    // ranges instead, allowing only a short media-clock rounding gap.
    let covered = 0;
    for (let i = 0; i < player.played.length; i++) {
      covered += player.played.end(i) - player.played.start(i);
    }
    const duration = player.duration;
    if (!Number.isFinite(duration) || duration <= 0 || covered <= 0 || duration - covered > 0.05) {
      if (!finished.has(player)) {
        status.textContent = `Play all of ${player.getAttribute('aria-label')} before downloading.`;
      }
      return;
    }
    finished.add(player);
    status.textContent = finished.size === players.length
      ? 'All clips finished. Complete any remaining answers and download.'
      : `${finished.size} of ${players.length} clips finished.`;
  });
}
document.getElementById('review').addEventListener('submit', event => {
  event.preventDefault();
  const missing = players.find(player => !finished.has(player));
  if (missing) {
    status.textContent = `Finish listening to ${missing.getAttribute('aria-label')} before downloading.`;
    missing.focus();
    return;
  }
  const answers = [...new FormData(event.currentTarget)].map(([round, choice]) => ({round, choice}));
  const url = URL.createObjectURL(new Blob([JSON.stringify({schema: __SCHEMA__, pack: '__PACK__', answers}, null, 2)], {type:'application/json'}));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'flash-voice-matches.json';
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 3000);
  status.textContent = 'Answers downloaded. Keep the file with the key for manual review.';
});
</script>
</html>
"""


def balanced_reference_sides(rng):
    # Each listening decision compares two voices of the same gender. Give
    # that pair one A and one B so always choosing a side cannot look like
    # distinguishing one gender's voices.
    result = {}
    for first, second in zip(VOICES[::2], VOICES[1::2], strict=True):
        sides = ["A", "B"]
        rng.shuffle(sides)
        result[first], result[second] = sides
    return result


def build_pairing(rng):
    choices = list(zip(VOICES, LANGUAGE_PAIRS, strict=True))
    rng.shuffle(choices)
    sides = balanced_reference_sides(rng)
    for index, (target, (ref_lang, query_lang)) in enumerate(choices, 1):
        slot = VOICES.index(target)
        other = VOICES[slot ^ 1]
        yield str(index), ref_lang, query_lang, target, other, sides[target]


def build_full_pairing(rng):
    # Every voice is heard as X in each language; every language pair has
    # two A and two B answers. Reverse one order so no target is always A or B.
    sides = balanced_reference_sides(rng)
    rows = []
    for direction, (reference, query) in enumerate(FULL_LANGUAGE_PAIRS):
        for target in VOICES:
            slot = VOICES.index(target)
            side = sides[target] if direction != 1 else ("B" if sides[target] == "A" else "A")
            rows.append((reference, query, target, VOICES[slot ^ 1], side))
    rng.shuffle(rows)
    for index, row in enumerate(rows, 1):
        yield str(index), *row


def active_rms(samples):
    # 20 ms at 8 kHz; ignore frames more than 20 dB below the peak frame.
    # This reduces level clues, not all perceptual loudness differences.
    frames = [samples[i:i + 160] for i in range(0, len(samples), 160)]
    energies = [sum(sample * sample for sample in frame) / len(frame) for frame in frames]
    peak = max(energies, default=0)
    if not peak:
        raise ValueError("Cannot match levels for empty or silent speech.")
    active = [(energy, len(frame)) for frame, energy in zip(frames, energies, strict=True)
              if energy >= peak / 100]
    return math.sqrt(sum(energy * length for energy, length in active) / sum(length for _, length in active))


def level_match(phone_wavs):
    decoded = {}
    for name, data in phone_wavs.items():
        with wave.open(io.BytesIO(data), "rb") as stream:
            if (stream.getnchannels(), stream.getsampwidth(), stream.getframerate()) != (1, 2, 8000):
                raise ValueError("Expected mono 8 kHz PCM phone audio.")
            frames = stream.getnframes()
            pcm = stream.readframes(frames)
        if len(pcm) != frames * 2:
            raise ValueError("Incomplete PCM phone audio.")
        samples = struct.unpack(f"<{frames}h", pcm)
        decoded[name] = (samples, active_rms(samples))
    # Reduce louder takes to the quietest one rather than boosting quiet audio.
    target = min(rms for _, rms in decoded.values())
    matched = {}
    for name, (samples, rms) in decoded.items():
        gain = target / rms
        output = io.BytesIO()
        with wave.open(output, "wb") as stream:
            stream.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
            stream.writeframes(struct.pack(f"<{len(samples)}h", *(round(sample * gain) for sample in samples)))
        matched[name] = output.getvalue()
    return matched


def render(source, output, rng, *, full=False, match_levels=False):
    wavs, corpus = read_manifest(source)
    if corpus != DEFAULT_CORPUS:
        raise ValueError("Use the default comparison smoke set so references read the same script.")
    matched = level_match({name: phone_audio(wav) for name, wav in wavs.items()}) if match_levels else None
    clips, rounds, converted = [], [], {}
    phone_owners = {}
    pairing = build_full_pairing(rng) if full else build_pairing(rng)
    for trial, ref_lang, query_lang, target, other, side in pairing:
        voices = (target, other) if side == "A" else (other, target)
        rows = {}
        markup = [f'<fieldset><legend>Round {trial}</legend>']
        for label, lang, voice in zip("ABX", (ref_lang, ref_lang, query_lang), (*voices, target), strict=True):
            name = f"{lang}-{voice}.wav"
            if name not in converted:
                phone = matched[name] if matched is not None else phone_audio(wavs[name])
                phone_hash = digest(phone)
                if phone_owners.setdefault(phone_hash, name) != name:
                    raise ValueError("Different voice/language clips produced identical phone audio.")
                converted[name] = (phone_hash, base64.b64encode(phone).decode("ascii"))
            phone_hash, audio = converted[name]
            rows[label] = {"language": lang, "voice": voice, "source_sha256": digest(wavs[name]),
                           "phone_sha256": phone_hash}
            markup.append(f'<p>Clip {label}</p><audio controls preload="none" aria-label="Round {trial} clip {label}" '
                          f'src="data:audio/wav;base64,{audio}"></audio>')
        markup.append(f'<label for="round-{trial}">Who does X sound like?</label>'
                      f'<select id="round-{trial}" name="{trial}" required>'
                      '<option value="">Choose an answer</option><option>A</option><option>B</option>'
                      '<option value="unsure">Unsure</option></select></fieldset>')
        clips.extend(markup)
        rounds.append({"round": trial, "correct": side, "clips": rows})

    pack = digest(json.dumps(rounds, sort_keys=True).encode("utf-8"))
    output.mkdir(parents=True, exist_ok=False)
    schema = 2 if full else 1
    page = PAGE.replace("__TRIALS__", "\n".join(clips)).replace("__PACK__", pack).replace("__SCHEMA__", str(schema))
    (output / "listen.html").write_text(page, encoding="utf-8")
    key = {"schema": schema, "pack": pack, "rounds": rounds}
    if match_levels:
        key["level_matching"] = LEVEL_MATCH_METHOD
    (output / "key.json").write_text(json.dumps(key, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", type=Path, required=True, help="Default comparison smoke output")
    parser.add_argument("--out", type=Path, required=True, help="New local matching-test directory")
    parser.add_argument("--full", action="store_true", help="All four voices in each of three language pairs (12 rounds)")
    parser.add_argument("--match-levels", action="store_true", help="Reduce volume differences in the offline test only")
    args = parser.parse_args()
    try:
        render(args.smoke, args.out, random.SystemRandom(), full=args.full, match_levels=args.match_levels)
    except (OSError, ValueError, KeyError, EOFError, wave.Error) as error:
        parser.exit(1, f"Voice matching: {error}\n")


if __name__ == "__main__":
    main()
