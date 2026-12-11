"""Evaluate a tiny Roman-Hinglish routing baseline; never rewrite input."""

import argparse
import ast
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re

# Thresholds are diagnostic presets, not selected using the held-out split.
POLICIES = {"word_majority": (1, 0.5), "conservative": (3, 0.95)}
ANNOTATORS = [f"Annotated by: Annotator {i}" for i in range(1, 4)]
LATIN_WORD = re.compile(r"[A-Za-z]+")
DEVA = re.compile(r"[\u0900-\u097f]")
NEUTRAL = re.compile(r"\S+")


def votes_for(row):
    """Allow only aligned positions whose token and label agree twice."""
    votes = defaultdict(Counter)
    for column in ANNOTATORS:
        try:
            entries = ast.literal_eval(row[column])
            ballot = {}
            for cell in entries:
                i = int(cell["index"])
                pair = (cell["key"], cell["value"])
                if i < 0 or i in ballot or not all(isinstance(s, str) for s in pair):
                    raise ValueError("Malformed annotator list")
                ballot[i] = pair
        except (TypeError, KeyError, SyntaxError, ValueError):
            continue
        for i, pair in ballot.items():
            votes[i][pair] += 1
    for _, counter in sorted(votes.items()):
        (word, tag), n = counter.most_common(1)[0]
        if n >= 2 and tag in {"hi", "en"} and LATIN_WORD.fullmatch(word):
            yield word, tag


def identity(text):
    # Do not count copies with different punctuation, URLs or mentions as
    # novel text. This still does not remove paraphrases or all near duplicates.
    text = re.sub(r"https?://\S+|@\w+", " ", text, flags=re.IGNORECASE)
    return " ".join(re.findall(r"[a-z0-9]+", text.casefold()))


def corpus(path):
    """Use mixed Hindi/English rows only, with no Devanagari in the sentence."""
    with path.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            text = row["Sentences"]
            if DEVA.search(text):
                continue
            labels = list(votes_for(row))
            if {tag for _, tag in labels} == {"hi", "en"}:
                yield identity(text), labels


def route(word, counts, policy):
    # Ignore surrounding sentence punctuation only for lookup. Keep internal
    # punctuation, mixed-case brands, account codes, acronyms and URLs.
    word = word.strip(".,!?:;()[]\"“”")
    if not LATIN_WORD.fullmatch(word) or (len(word) > 1 and word.isupper()) or any(
        ch.isupper() for ch in word[1:]
    ):
        return "keep"
    mins, ratio = policy
    hi, en = counts.get(word.lower(), (0, 0))
    return "hi" if hi >= mins and hi > en and hi / (hi + en) >= ratio else "keep"


def evaluate(cases, lexicon, policy):
    cm = Counter()
    for _, labels in cases:
        for word, tag in labels:
            cm[f"{tag}_{route(word, lexicon, policy)}"] += 1
    tp, fn, fp, tn = (cm[k] for k in ("hi_hi", "hi_keep", "en_hi", "en_keep"))
    if tp + fn == 0 or fp + tn == 0:
        raise ValueError("The evaluation set needs both Hindi and English labels.")
    return {
        "hi_routed": tp, "hi_kept": fn, "en_routed_to_hi": fp, "en_kept": tn,
        "hindi_route_precision": round(tp / (tp + fp), 6) if tp + fp else None,
        "hindi_route_recall": round(tp / (tp + fn), 6),
        "english_false_route_rate": round(fp / (fp + tn), 6),
    }


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--train", type=Path, required=True)
    parser.add_argument("--held-out", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("Output file must not exist.")
    if digest(args.train) == digest(args.held_out):
        parser.error("Training and evaluation files must be different.")
    training, heldout = list(corpus(args.train)), list(corpus(args.held_out))
    seen = {key for key, _ in training}
    tests = {}
    for key, labels in heldout:
        if key not in seen:
            tests.setdefault(key, labels)
    counts = defaultdict(Counter)
    for _, labels in dict(training).items():
        for word, tag in labels:
            counts[word.lower()][tag] += 1
    lexicon = {w: (c["hi"], c["en"]) for w, c in counts.items()}

    probes = [
        "Please dispatch se pehle battery backup check kar lijiye.",
        "Aap warranty details email kar dijiye, aur quotation bhej dijiye.",
        "Payment of ₹1,25,000 via UPI on 21 March. Order NW-51.",
        "Please share OT-750 and WhatsApp support@example.com.",
    ]
    policy = POLICIES["conservative"]
    def routed(text):
        return [(token, route(token, lexicon, policy)) for token in NEUTRAL.findall(text)]

    # Exercise the routing guard separately from token-labeled corpus scoring.
    adversarial_counts = {k: (100, 0) for k in ("nw", "ot", "upi", "whatsapp")}
    for token in ("₹1,25,000", "NW-51", "OT-750", "UPI", "WhatsApp", "support@example.com", "https://example.com"):
        if route(token, adversarial_counts, policy) != "keep":
            raise AssertionError(f"Protected token entered Hindi route: {token}")
    report = {
        "corpus": {"train_sha256": digest(args.train), "held_out_sha256": digest(args.held_out)},
        "unique_train_rows": len(seen),
        "held_out_rows": len(tests),
        "cross_split_duplicates_removed": sum(key in seen for key, _ in heldout),
        "within_test_duplicates_removed": sum(key not in seen for key, _ in heldout) - len(tests),
        "comparisons": {
            "all_latin_keep": evaluate(tests.items(), {}, policy),
            **{name: evaluate(tests.items(), lexicon, p) for name, p in POLICIES.items()},
        },
        "diagnostic_probes": {text: routed(text) for text in probes},
    }
    with args.out.open("x", encoding="utf-8") as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()

