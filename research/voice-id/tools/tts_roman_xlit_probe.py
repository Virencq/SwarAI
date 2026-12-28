"""Reproduce the offline AksharaLP plus conservative TTS routing pilot."""

import argparse
from collections import Counter, defaultdict
import json
import re
import subprocess
from pathlib import Path

from tts_roman_routing_probe import POLICIES, corpus, digest, route


MODEL_REVISION = "610c0fc730e20b4219badaeb5c4c716ee22f84b7"
TRAIN_SHA256 = "d17e256c92604bbadd4fcbcc7e82035985349551f9889e39afabbde8be8bc85f"
WORD = re.compile(r"[A-Za-z]+")
HINDI = re.compile(r"[\u0900-\u097f]+")
SPACE_TOKEN = re.compile(r"\S+")
WRAPPING = '.,!?:;()[]"“”'

NODE_RUNNER = """
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
globalThis.fetch = () => { throw new Error('Network disabled for this pilot'); };
const dir = process.argv[1];
const dict = process.argv[2] === 'dict';
const context = process.argv[3] === 'context';
const { loadFromDir } = await import(pathToFileURL(resolve(dir, 'aksharalp.mjs')));
const start = performance.now();
const engine = await loadFromDir(dir, { dict });
if (engine.info().hasDict !== dict) throw new Error('Unexpected dictionary load state');
const loadMs = performance.now() - start;
const request = JSON.parse(readFileSync(0, 'utf8'));
const rows = {};
const sentences = {};
if (context) {
  for (const [id, slots] of Object.entries(request.sentences)) {
    const t = performance.now();
    const result = engine.decodeSlots(slots, true);
    sentences[id] = { text: result.out, ms: +(performance.now()-t).toFixed(3) };
  }
} else for (const word of request.words) {
  const t = performance.now();
  const [best] = engine.word(word, 1);
  rows[word] = { text: best?.text ?? null, ms: +(performance.now()-t).toFixed(3) };
}
console.log(JSON.stringify({ node: process.version, load_ms: +loadMs.toFixed(3), rows, sentences }));
"""


def evaluate(assets, fixtures, train, use_dict, context):
    manifest = json.loads((fixtures / "tts_roman_xlit_assets.json").read_bytes())
    if manifest["revision"] != MODEL_REVISION or manifest["id"] != "sourojitdotcom/AksharaLP-1M-v2":
        raise ValueError("Unexpected model revision")
    files = manifest["files"] + (manifest["dict_files"] if use_dict else [])
    for name, size, expected in files:
        if Path(name).is_absolute() or ".." in Path(name).parts:
            raise ValueError(f"Invalid asset name: {name}")
        file = assets / name
        if file.stat().st_size != size or digest(file) != expected:
            raise ValueError(f"Incorrect asset: {name}")
    if digest(train) != TRAIN_SHA256:
        raise ValueError("Training file hash does not match the pinned COMI-LINGUA LID file")
    counts = defaultdict(Counter)
    for labels in dict(corpus(train)).values():
        for word, label in labels:
            counts[word.lower()][label] += 1
    lexicon = {word: (c["hi"], c["en"]) for word, c in counts.items()}
    suite = json.loads((fixtures / "tts_roman_xlit_holdout.json").read_bytes())
    policy = POLICIES["conservative"]

    def select(token):
        body = token.strip(WRAPPING)
        word = body.lower()
        if not WORD.fullmatch(word) or len(word) > 32 or route(token, lexicon, policy) != "hi":
            return None
        return word

    eligible = sorted({w for case in suite for t in SPACE_TOKEN.findall(case["text"]) if (w := select(t))})
    sentences = {
        case["id"]: [["x", w] if (w := select(t)) else ["fix", t] for t in SPACE_TOKEN.findall(case["text"])]
        for case in suite
    }
    proc = subprocess.run(
        ["node", "--input-type=module", "-e", NODE_RUNNER, str(assets.resolve()), "dict" if use_dict else "core", "context" if context else "word"],
        input=json.dumps({"words": eligible, "sentences": sentences}), encoding="utf-8", capture_output=True, timeout=90, check=True,
    )
    model = json.loads(proc.stdout)
    rows, totals = [], Counter()
    for case in suite:
        words = []
        expected_words = case["hindi"]
        source_count = len(sentences[case["id"]])
        proposals = model["sentences"][case["id"]]["text"] if context else [None] * source_count
        if len(proposals) != source_count:
            raise ValueError(f"Unexpected token count: {case['id']}")
        contextual = iter(proposals)

        def transform(match):
            token = match.group(0)
            key = token.strip(WRAPPING).lower()
            target = expected_words.get(key)
            picked = select(token)
            proposal = next(contextual)
            if not picked and context and proposal != token:
                raise ValueError(f"Decoder unexpectedly changed a protected token: {case['id']}")
            pred = (proposal if context else model["rows"][picked]["text"]) if picked else None
            # Keep the source unchanged unless the entire candidate is Devanagari.
            valid = pred and HINDI.fullmatch(pred)
            output = WORD.sub(lambda _: pred, token, count=1) if valid else token
            kind = ("correct" if pred in target else ("wrong_spelling" if valid else "missed_hindi")) if target else (
                "changed_control" if output != token else "preserved_control"
            )
            critical = key in case.get("critical", [])
            totals[kind] += 1
            if critical and kind != "correct":
                totals["incorrect_critical"] += 1
            if target or kind == "changed_control":
                words.append({"input": token, "output": output, "expected": target, "kind": kind, "critical": critical})
            return output

        text = case["text"]
        transformed = SPACE_TOKEN.sub(transform, text)
        if not set(expected_words).issubset({r["input"].strip(WRAPPING).lower() for r in words}):
            raise ValueError(f"Fixture contains an unmatched word: {case['id']}")
        rows.append({"id": case["id"], "input": text, "output": transformed, "disagreements_and_hindi": words})
    return {"model":manifest["id"],"revision":MODEL_REVISION, "comi_train_sha256":TRAIN_SHA256,
            "dictionary_pack":use_dict,"context":context,"totals":dict(totals),"cases":rows,"model_timings":model}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--train", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--dict", action="store_true", help="Use the pinned optional dictionary pack.")
    parser.add_argument("--context", action="store_true", help="Use the dictionary context decoder with frozen token routes.")
    args = parser.parse_args()
    if args.context and not args.dict:
        parser.error("--context requires --dict.")
    if args.out.exists():
        parser.error("Output file must not exist.")
    fixtures = Path(__file__).resolve().parent.parent / "tests" / "fixtures"
    report = evaluate(args.assets, fixtures, args.train, args.dict, args.context)
    with args.out.open("x", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()

