"""Trace the pinned Mithi Flash front end without synthesizing audio."""

import argparse
import importlib
import importlib.metadata
import json
from pathlib import Path

from tts_mithi_flash_probe import checked_module


def trace(frontend, vocab, text, language):
    frontend._init_g2p(language)
    original = frontend._g2p.copy()
    runs = []

    def record(lang, convert):
        def wrapped(chunk):
            result = convert(chunk)
            runs.append({"g2p": lang, "text": chunk, "raw_phones": result[0]})
            return result
        return wrapped

    try:
        for lang in {"en", language}:
            frontend._g2p[lang] = record(lang, original[lang])
        normal, phones = frontend.phonemes(text, language)
    finally:
        frontend._g2p.update(original)

    # Mirror the already-pinned runner's grouping check, without loading weights.
    ids = [0, *(vocab[c] for c in phones if c in vocab), 0]
    _, group_count = frontend.token_words(ids)
    words = frontend.words_of(text, normal)
    return {
        "text": text, "language": language, "normalized": normal,
        "runs": runs, "phones": phones,
        "word_groups": words, "phone_group_count": group_count,
        "uses_word_context": group_count == len(words),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output file must not already exist.")
    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    manifest = json.loads((fixtures / "tts_mithi_flash_assets.json").read_bytes())
    assets = args.assets.resolve()
    checked_module(assets, manifest)
    frontend = importlib.import_module("mithi_tts.frontend")
    vocab = json.loads((assets / "config.json").read_bytes())["kokoro"]["vocab"]
    rows = {}
    for name, rel in (
        ("quotation", "tts_one_line_quality_gate.json"),
        ("dispatch", "tts_dispatch_holdout.json"),
    ):
        cases = json.loads((fixtures / rel).read_bytes())["variants"]
        for variant in ("roman", "mixed", "spoken"):
            rows[f"{name}/{variant}"] = trace(frontend, vocab, cases[variant], "hi")
    tests = {
        "english-control": ("Please check the battery backup before dispatch.", "en"),
        "english-amount-date": ("The warranty starts on 21 March. The balance is ₹1,25,000.", "en"),
        "hindi-loanword": ("नमस्ते, आपका ऑर्डर कल भेजा जाएगा।", "hi"),
    }
    for label, (text, language) in tests.items():
        rows[label] = trace(frontend, vocab, text, language)
    from phonemizer.backend import EspeakBackend

    report = {
        "revision": manifest["revision"],
        "dependencies": {package: importlib.metadata.version(package) for package in
                         ("misaki", "espeakng-loader", "phonemizer-fork", "spacy")},
        "espeak_en_in_available": "en-in" in EspeakBackend.supported_languages(),
        "rows": rows,
    }
    with args.out.open("x", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()

