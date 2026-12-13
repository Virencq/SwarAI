"""Trace the pinned upstream text processing without synthesizing a voice."""
import argparse
from importlib.metadata import version
import json
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "runtime"))
from mithi_flash_worker import load_runner, verify_assets

for env in ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE"):
    os.environ[env] = "1"
for env in ("FR3_TN_LONG_DIGITS", "FR3_TN_URL_SPELL", "FR3_TN_STRICT", "CHUNK_MAX_CHARS", "CHUNK_MIN_CHARS"):
    os.environ.pop(env, None)
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--assets", type=Path, required=True, help="Path to the pinned Flash model directory")
root = parser.parse_args().assets.resolve()
revision, _, source = verify_assets(root)
load_runner(root, source)
from mithi_tts import frontend as fe

fe._init_g2p("hi")
calls = []
for lang in ("en", "hi"):
    original = fe._g2p[lang]
    def observe(run, lang=lang, original=original):
        data = original(run)
        calls.append({"g2p": lang, "run": run, "phonemes_before_filter": data[0]})
        return data
    fe._g2p[lang] = observe

cases = [
    ("payment-before-roman", "Packing se pehle advance jama kijiye.", "hi"),
    ("payment-before-mixed", "Packing से पहले advance जमा कीजिए।", "hi"),
    ("payment-after-roman", "Packing ke baad advance jama kijiye.", "hi"),
    ("payment-after-mixed", "Packing के बाद advance जमा कीजिए।", "hi"),
    ("quote-exclusion-roman", "Quotation mein delivery charge shamil nahin hai.", "hi"),
    ("quote-exclusion-mixed", "Quotation में delivery charge शामिल नहीं है।", "hi"),
    ("manual-ambiguous-roman", "Main power on mat kijiye.", "hi"),
    ("manual-ambiguous-mixed", "Main power on मत कीजिए।", "hi"),
    ("pure-hindi", "पैकिंग के बाद अग्रिम राशि जमा कीजिए।", "hi"),
    ("pure-english", "Pay the advance after packing.", "en"),
]
details=[]
for name,text,mode in cases:
    calls.clear()
    norm, phones = fe.phonemes(text, mode)
    words = fe.words_of(text, norm)
    membership, count = fe.token_words([0, *(fe.VOCAB[p] for p in phones), 0])
    assert len(membership) == len(phones) + 2
    details.append({"case":name,"input":text,"mode":mode,"normalized":norm,"calls":calls.copy(),
                    "phonemes":phones,"word_count":len(words),"phoneme_groups":count,
                    "passes_word_group_alignment":len(words)==count})
assert all({c["g2p"] for c in r["calls"]}=={"en"} for r in details[:8] if r["case"].endswith("-roman"))
assert all({c["g2p"] for c in r["calls"]}=={"en","hi"} for r in details[:8] if r["case"].endswith("-mixed"))
assert all({c["g2p"] for c in r["calls"]}=={r["mode"]} for r in details[8:])
print(json.dumps({"model_revision":revision,"weights_loaded":False,
                  "dependencies":{n:version(n) for n in ("misaki","phonemizer-fork","espeakng-loader","en-core-web-sm")},
                  "cases":details},ensure_ascii=False,indent=2))
