"""Measure whether an existing English dictionary prevents Roman word-routing mistakes."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re

from tts_roman_routing_probe import POLICIES, corpus, digest, route

ASSETS = {
    "train": "d17e256c92604bbadd4fcbcc7e82035985349551f9889e39afabbde8be8bc85f",
    "onnx/model_quantized.onnx": "60726865be6518c4b83cb4cd1e92a21f2ff4631ae7955c707294d52e3aa9f4cd",
    "config.json": "1fb8145062cdb4556e230417d8221efbaaf4fe822c00faf9ec0ce07f0b64cf48",
    "tokenizer.json": "197d4cc5406ee12cc50c8b5511f2393cc32d9db321545979ce041c1199178356",
    "us_gold.json": "dc414872a49a28ae6c141463d502fd945f3b2fde040484fdc47d00cc4612686f",
    "us_silver.json": "de8f67be911bb6c659187b4a65fd966b6a30e56350e0f790d763210b053ac475",
    "gb_gold.json": "29e62f4b60261c88f7f3c2c7811ca3825978948090b72d2b27d565b729282f71",
    "gb_silver.json": "48131e2d92ccc41655f4543e87e0f938e71463eb5a54be7f0693bb712ebb6bce",
}
PUNC = '.,!?:;()[]"“”'
POLICY_NAMES = ("baseline", "context_095", "rescue_outside_english", "homograph_context")


def eligible(token):
    word = token.strip(PUNC)
    return (bool(re.fullmatch(r"[A-Za-z]{2,}", word)) and not word.isupper()
            and not any(c.isupper() for c in word[1:]) and word.casefold() not in {"neway", "march"})


def score_cases(items, model, train, english):
    records = []
    counts = {p: Counter() for p in POLICY_NAMES}
    for case in items:
        words = case["text"].split()
        normalized = [w.strip(PUNC).lower() for w in words]
        if not set(case.get("critical", [])) <= set(case["hindi"]) <= set(normalized):
            raise ValueError(f"Invalid annotation for {case['id']}")
        model_scores = model(words)
        base_mask = [eligible(w) and route(w, train, POLICIES["conservative"]) == "hi" for w in words]
        # Two distinct non-English lexical hits activate this experimental route.
        # Do not count repeated tokens as independent language signals.
        mixed_evidence = len({w for w, routed in zip(normalized, base_mask, strict=True)
                              if routed and w not in english}) >= 2
        tokens = []
        for raw, word, baseline, score in zip(words, normalized, base_mask, model_scores, strict=True):
            is_hindi = word in case["hindi"]
            is_critical = word in case.get("critical", [])
            safe_shape = eligible(raw)
            is_english = word in english
            context = safe_shape and score >= 0.95
            rescued = baseline or (context and not is_english)
            compared = {
                "baseline": baseline,
                "context_095": context,
                "rescue_outside_english": rescued,
                # Keep an English-looking lexical hit only if context agrees.
                "homograph_context": mixed_evidence and rescued and (not is_english or context),
            }
            for policy, routed in compared.items():
                counts[policy]["hindi_kept" if is_hindi else "other_kept"] += not routed
                counts[policy]["hindi_routed" if is_hindi else "other_routed"] += routed
                counts[policy]["critical_missed"] += is_critical and not routed
                counts[policy]["ineligible_routed"] += not safe_shape and routed
            tokens.append({"token": raw, "hindi": is_hindi, "critical": is_critical,
                           "eligible": safe_shape, "in_english_lexicon": is_english,
                           "context_hi_or_ur": score, "route": compared})
        records.append({"id": case["id"], "mixed_evidence": mixed_evidence, "tokens": tokens})
    return {"counts": {p: dict(c) for p, c in counts.items()}, "rows": records}


def make_predictor(root):
    import numpy as np
    import onnxruntime as ort
    from tokenizers import Tokenizer

    tokenizer = Tokenizer.from_file(str(root / "tokenizer.json"))
    labels = json.loads((root / "config.json").read_bytes())["id2label"]
    indic = [i for i in range(len(labels)) if labels[str(i)] in {"hi", "ur"}]
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 2
    opts.inter_op_num_threads = 1
    engine = ort.InferenceSession(str(root / "onnx/model_quantized.onnx"),
                                  sess_options=opts, providers=["CPUExecutionProvider"])

    def predict(words):
        encoded = tokenizer.encode(words, is_pretokenized=True, add_special_tokens=True)
        values = {"input_ids": encoded.ids, "attention_mask": encoded.attention_mask,
                  "token_type_ids": encoded.type_ids}
        inputs = {i.name: np.array([values[i.name]], dtype=np.int64) for i in engine.get_inputs()}
        logits = engine.run(None, inputs)[0][0]
        probability = np.exp(logits - logits.max(axis=-1, keepdims=True))
        probability /= probability.sum(axis=-1, keepdims=True)
        first = {}
        for i, word_index in enumerate(encoded.word_ids):
            if word_index is not None and word_index not in first:
                first[word_index] = round(float(sum(probability[i, k] for k in indic)), 7)
        if set(first) != set(range(len(words))):
            raise ValueError("Word alignment failed")
        return [first[i] for i in range(len(words))]

    return predict


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--wordlid", required=True, type=Path)
    p.add_argument("--misaki-data", required=True, type=Path)
    p.add_argument("--train", required=True, type=Path)
    p.add_argument("--out", required=True, type=Path)
    args = p.parse_args()
    if args.out.exists():
        p.error("Output path must not exist.")
    files = {k: (args.train if k == "train" else
                 (args.misaki_data if k.endswith(("gold.json", "silver.json")) else args.wordlid) / k)
             for k in ASSETS}
    for k, expected in ASSETS.items():
        if digest(files[k]) != expected:
            raise ValueError(f"Unexpected asset digest: {k}")
    word_counts = defaultdict(Counter)
    for pairs in dict(corpus(args.train)).values():
        for word, tag in pairs:
            word_counts[word.lower()][tag] += 1
    train = {w: (count["hi"], count["en"]) for w, count in word_counts.items()}
    english = {w.casefold() for k, path in files.items()
               if k.endswith(("gold.json", "silver.json")) for w in json.loads(path.read_bytes())}
    predictor = make_predictor(args.wordlid)
    fixtures = Path(__file__).resolve().parents[1] / "tests" / "fixtures"
    results = {}
    for name in ("tts_roman_xlit_holdout.json", "tts_roman_guard_holdout.json"):
        path = fixtures / name
        result = score_cases(json.loads(path.read_bytes()), predictor, train, english)
        results[name] = {"fixture_sha256": digest(path), **result}
        print(name, json.dumps(result["counts"], sort_keys=True))
    with args.out.open("x", encoding="utf-8") as out:
        json.dump({"assets": ASSETS, "results": results}, out, ensure_ascii=False, separators=(",", ":"))
        out.write("\n")


if __name__ == "__main__":
    main()
