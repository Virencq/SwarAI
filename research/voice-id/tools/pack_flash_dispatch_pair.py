"""Generate a private, two-clip Ahana listening comparison on local Flash."""

import argparse
import base64
import hashlib
import io
import json
from pathlib import Path
import secrets
import shutil
import subprocess
import wave

from pack_flash_listening import phone_audio
from smoke_flash_preview import validated_preview_wav


DISPATCH_SCRIPTS = (
    ("latin", "Battery backup check से पहले dispatch मत करिए।"),
    ("devanagari", "Battery backup check से पहले डिस्पैच मत करिए।"),
)

PACE_SCRIPTS = {
    "hindi_in": "बैटरी बैकअप की जाँच से पहले सामान मत भेजिए।",
    "english_in": "Do not dispatch the goods before checking the battery backup.",
    "hinglish_in": DISPATCH_SCRIPTS[1][1],
}

SEAL_SCRIPTS = (
    ("broken", "अगर seal टूटी है तो shipment स्वीकार मत कीजिए।"),
    ("intact", "अगर seal सही है तो shipment स्वीकार कीजिए।"),
)
SEAL_ACTIONS = {"broken": "Do not accept if the seal is broken.",
                "intact": "Accept if the seal is intact."}


GST_SCRIPTS = (
    ("included", "The quote is eighteen thousand seven hundred and fifty rupees and includes GST."),
    ("added", "The quote is eighteen thousand seven hundred and fifty rupees. GST will be added to the price."),
)
GST_TREATMENT = {"included": "GST is already included.", "added": "GST will be added separately."}


DIMENSION_SCRIPTS = (
    ("shorter_length", "Gasket की लंबाई एक दशमलव पाँच मिलीमीटर और चौड़ाई दो दशमलव पाँच मिलीमीटर है।"),
    ("longer_length", "Gasket की लंबाई दो दशमलव पाँच मिलीमीटर और चौड़ाई एक दशमलव पाँच मिलीमीटर है।"),
)
DIMENSION_VALUES = {"shorter_length": ("1.5", "2.5"), "longer_length": ("2.5", "1.5")}


# NANPA reserves 555-0100 through 555-0199 for fictional use.
# The last two positions swap; both productions keep the same other digits.
CALLBACK_NUMBERS = {"tail_06": "+12025550106", "tail_60": "+12025550160"}
CALLBACK_SCRIPTS = (
    ("tail_06", "Call back at +1 202 555 0106."),
    ("tail_60", "Call back at +1 202 555 0160."),
)


CRORE_SCRIPTS = (
    ("fractional", "Demo quotation ₹2.5Cr का है।"),
    ("integer", "Demo quotation ₹25Cr का है।"),
)
CRORE_AMOUNTS = {"fractional": 25000000, "integer": 250000000}


def pack(port, out, *, compare_pace=False, compare_seal=False, compare_gst=False,
         compare_dimensions=False, compare_callback=False, compare_crore=False,
         pace_language=None):
    if out.exists():
        raise ValueError("Choose a new output directory")
    if sum((compare_pace, compare_seal, compare_gst, compare_dimensions, compare_callback, compare_crore)) > 1:
        raise ValueError("Choose either pace, seal, GST, dimensions, callback or crore, not a combination")
    if pace_language is not None and (not compare_pace or pace_language not in PACE_SCRIPTS):
        raise ValueError("Choose a supported pace language with --pace")
    language = "english_in" if compare_gst or compare_callback else "hinglish_in"
    if compare_pace:
        # Reuse one generated waveform so the only intended difference is pace.
        language = pace_language or "hinglish_in"
        script = PACE_SCRIPTS[language]
        pairs = [("normal", script), ("faster", script)]
    elif compare_gst:
        pairs = list(GST_SCRIPTS)
    elif compare_dimensions:
        pairs = list(DIMENSION_SCRIPTS)
    elif compare_callback:
        pairs = list(CALLBACK_SCRIPTS)
    elif compare_crore:
        pairs = list(CRORE_SCRIPTS)
    else:
        pairs = list(SEAL_SCRIPTS if compare_seal else DISPATCH_SCRIPTS)
    secrets.SystemRandom().shuffle(pairs)
    labels, key, rendered = [], [], {}
    for label, (variant, script) in zip("AB", pairs, strict=True):
        if script not in rendered:
            wav, duration, _ = validated_preview_wav(
                f"http://127.0.0.1:{port}", "/v1/audio/speech/flash-preview",
                {"text": script, "voice": "f1_female_natural", "language": language}, f"Clip {label}",
            )
            rendered[script] = wav, duration
        wav, duration = rendered[script]
        phone = phone_audio(wav, faster=variant=="faster")
        with wave.open(io.BytesIO(phone), "rb") as samples:
            phone_duration = samples.getnframes() / samples.getframerate()
        audio = base64.b64encode(phone).decode("ascii")
        labels.append(f'<section><h2>Clip {label}</h2><audio controls preload="metadata" '
                      f'aria-label="Clip {label}" src="data:audio/wav;base64,{audio}"></audio>'
                      f'<label for="heard-{label}">What did you hear in clip {label}?</label>'
                      f'<textarea id="heard-{label}" rows="2" maxlength="500"></textarea></section>')
        key.append({"clip": label, "variant": variant, "script": script, "duration_s": duration,
                    **({"expected_action": SEAL_ACTIONS[variant]} if compare_seal else {}),
                    **({"expected_amount_inr": 18750, "expected_tax": GST_TREATMENT[variant]} if compare_gst else {}),
                    **({"expected_length": DIMENSION_VALUES[variant][0],
                        "expected_width": DIMENSION_VALUES[variant][1],
                        "expected_unit": "mm"} if compare_dimensions else {}),
                    **({"expected_callback": CALLBACK_NUMBERS[variant]} if compare_callback else {}),
                    **({"expected_amount_inr": CRORE_AMOUNTS[variant]} if compare_crore else {}),
                    "phone_duration_s": phone_duration,
                    "full_wav_sha256": hashlib.sha256(wav).hexdigest(),
                    "phone_wav_sha256": hashlib.sha256(phone).hexdigest()})

    if len({row["phone_wav_sha256"] for row in key}) != 2:
        raise ValueError("Both inputs returned the same phone audio; do not present them as two different takes")
    if compare_pace:
        durations = {row["variant"]: row["phone_duration_s"] for row in key}
        if durations["faster"] >= durations["normal"]:
            raise ValueError("The faster phone clip did not come out shorter")
    pair_id = hashlib.sha256("".join(row["phone_wav_sha256"] for row in key).encode("ascii")).hexdigest()[:16]
    page = """<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy"
 content="default-src 'none'; media-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; form-action 'none'">
<title>Two voice clips</title>
<style>body{margin:24px auto;padding:0 16px;max-width:40rem;font:18px system-ui}audio,textarea{box-sizing:border-box;width:100%}label{display:block;margin-top:.5rem}</style>
<main><h1>Two voice clips</h1>
<p>Listen once to each phone-quality clip. Write the instruction you heard for each one.
If something is unclear, write that instead of guessing. Notes stay here unless you save or share them.</p>
""" + "\n".join(labels) + """
<label for="choice">Which clip was easier to understand?</label>
<select id="choice"><option value="">Choose one</option><option value="A">A</option>
<option value="B">B</option><option value="same">About the same</option>
<option value="neither">Neither was clear</option></select>
<p><button type="button" id="save">Save listening notes</button></p>
<p id="feedback" role="status"></p>
</main>
<script>
document.getElementById("save").addEventListener("click", () => {
  const value = id => document.getElementById(id).value.trim();
  const A = value("heard-A"), B = value("heard-B"), clearer = value("choice");
  const feedback = document.getElementById("feedback");
  if (!A || !B || !clearer) {
    feedback.textContent = "Add what you heard in both clips and choose which was clearer.";
    return;
  }
  const notes = {pair_id: "__PAIR_ID__", heard: {A, B}, clearer};
  const url = URL.createObjectURL(new Blob([JSON.stringify(notes, null, 2)], {type: "application/json"}));
  const link = document.createElement("a");
  link.href = url;
  link.download = "flash-dispatch-notes.json";
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  feedback.textContent = "Download requested. Nothing was uploaded.";
});
</script></html>
"""
    out.mkdir(parents=True, exist_ok=False)
    if compare_gst:
        page = page.replace(
            "Write the instruction you heard for each one.",
            "Write the quoted amount and what happens to GST in each clip.",
        )
    if compare_dimensions:
        page = page.replace(
            "Write the instruction you heard for each one.",
            "Write the length, width and unit you heard in each clip.",
        )
    if compare_callback:
        page = page.replace(
            "Write the instruction you heard for each one.",
            "Write the full callback number for each clip, including the plus and country code. Do not dial either number.",
        )
    if compare_crore:
        page = page.replace(
            "Write the instruction you heard for each one.",
            "Write the exact quoted amount and its currency from each clip. Use words or digits.",
        )
    if compare_seal or compare_gst or compare_dimensions or compare_callback or compare_crore:
        page = page.replace("flash-dispatch-notes.json", "flash-listening-notes.json")
    (out / "listen.html").write_text(page.replace("__PAIR_ID__", pair_id), encoding="utf-8")
    (out / "key.json").write_text(json.dumps({
        "pair_id": pair_id, "voice": "Ahana", "scope": "manual listening only",
        "language": language,
        "comparison": ("callback_digits" if compare_callback else
                       "crore_amount" if compare_crore else
                       "ordered_dimensions" if compare_dimensions else
                       "gst_treatment" if compare_gst else "seal_instruction" if compare_seal else
                       "pace_1.00_vs_1.08" if compare_pace else "dispatch_spelling"),
        "meaning": ("Score the plus and all digits in order. Ignore separators only." if compare_callback else
                    "Score the exact rupee amount for each clip, including its scale." if compare_crore else
                    "Score length, width and unit separately. A swap is not a pass." if compare_dimensions else
                    "Score the amount and GST treatment separately for each clip." if compare_gst else
                    "Read the expected action for each clip independently." if compare_seal else
                    "Do not dispatch before checking the battery backup."),
        "clips": key,
    }, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787, help="Running Flash preview port on 127.0.0.1")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--seal", action="store_true", help="Compare accept and refuse shipment instructions")
    mode.add_argument("--gst", action="store_true", help="Compare GST included versus added in an Indian English quote")
    mode.add_argument("--dimensions", action="store_true", help="Check length, width and unit in two mixed-script lines")
    mode.add_argument("--callback", action="store_true", help="Check country code and full callback digits in two fictional numbers")
    mode.add_argument("--crore", action="store_true", help="Compare two easily confused rupee amounts in Hinglish")
    mode.add_argument("--pace", action="store_true", help="Compare one Ahana take at 1.00x and 1.08x")
    parser.add_argument("--pace-language", choices=tuple(PACE_SCRIPTS),
                        help="Language for --pace (default: hinglish_in)")
    parser.add_argument("--out", type=Path, required=True, help="New local output directory")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if args.pace_language and not args.pace:
        parser.error("--pace-language requires --pace")
    if not shutil.which("ffmpeg"):
        parser.error("Install FFmpeg to make the phone-quality copies")
    try:
        pack(args.port, args.out, compare_pace=args.pace, compare_seal=args.seal,
             compare_gst=args.gst, compare_dimensions=args.dimensions, compare_callback=args.callback,
             compare_crore=args.crore, pace_language=args.pace_language)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Listening pair failed: {error}\n")
    print(f"Open {args.out / 'listen.html'} locally. Keep the answer key separate.")


if __name__ == "__main__":
    main()
