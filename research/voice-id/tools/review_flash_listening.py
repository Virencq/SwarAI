"""Pair a completed offline listening form with its answer key for human review."""

import argparse
import json
from pathlib import Path
import re

from pack_flash_listening import digest
from pack_flash_voice_match import FULL_LANGUAGE_PAIRS, LEVEL_MATCH_METHOD
from smoke_flash_preview import CORPORA, DEFAULT_CORPUS, LINES, VOICES, prompt_for

CLIP_IDS = tuple(f"{group}{number}" for group in "ABC" for number in range(1, 5))
MAX_JSON = 64 * 1024


def load(path):
    with path.open("rb") as file:
        raw = file.read(MAX_JSON + 1)
    if len(raw) > MAX_JSON:
        raise ValueError(f"{path.name}: file is too large")
    return json.loads(raw)


def index_rows(rows, ids, label, *, field="id"):
    if not isinstance(rows, list) or len(rows) != len(ids):
        raise ValueError(f"Expected exactly {len(ids)} {label}")
    indexed = {}
    for row in rows:
        row_id = row.get(field) if isinstance(row, dict) else None
        if row_id not in ids or row_id in indexed:
            raise ValueError(f"Missing, unknown or duplicate ID in {label}")
        indexed[row_id] = row
    return indexed


def text_field(row, name, limit, *, required=False):
    value = row.get(name)
    if not isinstance(value, str) or len(value) > limit or (required and not value.strip()):
        raise ValueError(f"{row['id']}: invalid {name}")
    return value


def pair_review(key, results):
    for payload in (key, results):
        if not isinstance(payload, dict) or type(payload.get("schema")) is not int or payload["schema"] != 1:
            raise ValueError("Expected schema 1 answer key and listening results")
    clips = index_rows(key.get("clips"), CLIP_IDS, "answer-key clips")
    pack = digest(json.dumps(key["clips"], sort_keys=True, ensure_ascii=False).encode("utf-8"))
    if key.get("pack") != pack or results.get("pack") != pack:
        raise ValueError("Pack ID does not match. Use the key from the same listening sheet.")

    corpus = clips[CLIP_IDS[0]].get("corpus", DEFAULT_CORPUS)
    if corpus not in CORPORA or any(clip.get("corpus", DEFAULT_CORPUS) != corpus for clip in clips.values()):
        raise ValueError("Answer key contains mixed or unknown listening corpora")

    responses = index_rows(results.get("responses"), CLIP_IDS, "clip responses")
    choices = index_rows(results.get("sets"), tuple("ABC"), "set responses")
    languages_seen = set()
    phone_hashes = {}
    groups = []
    for group in "ABC":
        group_clips = [clips[f"{group}{n}"] for n in range(1, 5)]
        language = group_clips[0].get("language")
        if (not isinstance(language, str) or language not in LINES or language in languages_seen
                or any(clip.get("language") != language for clip in group_clips)):
            raise ValueError(f"Set {group}: invalid language roster")
        languages_seen.add(language)
        voices_seen = set()
        choice = choices[group]
        distinct = choice.get("distinct")
        if distinct not in ("yes", "similar", "unsure"):
            raise ValueError(f"Set {group}: choose a distinctness answer")
        reviewed = []
        for clip in group_clips:
            voice = clip.get("voice")
            if voice not in VOICES or voice in voices_seen or clip.get("expected") != prompt_for(language, voice, corpus):
                raise ValueError(f"Set {group}: invalid voice or reference text")
            voices_seen.add(voice)
            for field in ("source_sha256", "phone_pcm_sha256"):
                if not re.fullmatch(r"[0-9a-f]{64}", text_field(clip, field, 64)):
                    raise ValueError(f"{clip['id']}: invalid {field}")
            phone_hash = clip["phone_pcm_sha256"]
            if phone_hash in phone_hashes:
                raise ValueError(f"{phone_hashes[phone_hash]} and {clip['id']} have identical phone audio")
            phone_hashes[phone_hash] = clip["id"]
            answer = responses[clip["id"]]
            heard = text_field(answer, "heard", 700, required=True)
            rating = answer.get("naturalness")
            if type(rating) is not int or not 1 <= rating <= 5:
                raise ValueError(f"{clip['id']}: naturalness must be from 1 to 5")
            reviewed.append({"id": clip["id"], "voice": voice, "expected": clip["expected"],
                             "heard": heard, "naturalness": rating})
        result_set = {"id": group, "language": language, "distinct": distinct,
                      "notes": text_field(choice, "notes", 1000), "clips": reviewed}
        if corpus == DEFAULT_CORPUS:
            result_set["expected"] = LINES[language]
        groups.append(result_set)
    return {"schema": 1, "pack": pack, "corpus": corpus,
            "assessment": "human_review_required", "sets": groups}



def pair_voice_matches(key, results):
    for payload in (key, results):
        if not isinstance(payload, dict) or type(payload.get("schema")) is not int or payload["schema"] not in (1, 2):
            raise ValueError("Expected schema 1 or 2 voice-match key and results")
    schema = key["schema"]
    if results["schema"] != schema:
        raise ValueError("Voice-match key and results must have the same version")
    full = schema == 2
    ids = tuple(str(i) for i in range(1, 13 if full else 5))
    rounds = index_rows(key.get("rounds"), ids, "voice-match key rounds", field="round")
    answers = index_rows(results.get("answers"), ids, "voice-match answers", field="round")
    pack = digest(json.dumps(key["rounds"], sort_keys=True).encode("utf-8"))
    if key.get("pack") != pack or results.get("pack") != pack:
        raise ValueError("Pack ID does not match. Use the key from the same voice-matching sheet.")

    targets, reference_sides, reviewed = set(), [], []
    clip_hashes, phone_owners = {}, {}
    pair_sides = {pair: [] for pair in FULL_LANGUAGE_PAIRS}
    voice_sides = {voice: set() for voice in VOICES}
    for name in ids:
        row = rounds[name]
        side, clips = row.get("correct"), row.get("clips")
        if side not in ("A", "B") or not isinstance(clips, dict) or set(clips) != {"A", "B", "X"}:
            raise ValueError(f"Round {name}: invalid key choices")
        for clip in clips.values():
            if not isinstance(clip, dict) or clip.get("voice") not in VOICES or clip.get("language") not in tuple(LINES):
                raise ValueError(f"Round {name}: invalid language or voice")
            for field in ("source_sha256", "phone_sha256"):
                value = clip.get(field)
                if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value):
                    raise ValueError(f"Round {name}: invalid {field}")
        a, b, x = (clips[label] for label in ("A", "B", "X"))
        pair = (a["language"], x["language"])
        target = (x["voice"], pair) if full else x["voice"]
        if (a["voice"] == b["voice"] or a["voice"][0] != b["voice"][0] or a["language"] != b["language"]
                or x["language"] == a["language"] or x["voice"] != clips[side]["voice"] or target in targets
                or (full and pair not in pair_sides)
                or len({clip["phone_sha256"] for clip in clips.values()}) != 3):
            raise ValueError(f"Round {name}: inconsistent voice contrast")
        for clip in clips.values():
            identity = (clip["language"], clip["voice"])
            hashes = (clip["source_sha256"], clip["phone_sha256"])
            if clip_hashes.setdefault(identity, hashes) != hashes:
                raise ValueError(f"Round {name}: different hashes for the same clip")
            if phone_owners.setdefault(hashes[1], identity) != identity:
                raise ValueError(f"Round {name}: different voice/language clips have identical phone audio")
        targets.add(target)
        if full:
            pair_sides[pair].append(side)
            voice_sides[x["voice"]].add(side)
        reference_sides.append(side)
        choice = answers[name].get("choice")
        if choice not in ("A", "B", "unsure"):
            raise ValueError(f"Round {name}: choose A, B or unsure")
        reviewed.append({
            "round": name, "choice": choice, "correct_reference": side,
            "reference_language": a["language"], "target_language": x["language"],
            "reference_voices": {"A": a["voice"], "B": b["voice"]},
            "target_voice": x["voice"],
            "result": "unsure" if choice == "unsure" else "match" if choice == side else "different",
        })
    groups = pair_sides.values() if full else (reference_sides,)
    if any(sorted(sides) != ["A", "A", "B", "B"] for sides in groups):
        raise ValueError("Voice-match key is not balanced across references")
    if full and any(sides != {"A", "B"} for sides in voice_sides.values()):
        raise ValueError("A voice always uses the same answer position")
    # Never use an overall score to hide a confusing same-gender pair.
    # These are descriptive counts only; rounds can reuse the same clips.
    by_voice_pair = {}
    for row in reviewed:
        voices = tuple(sorted(row["reference_voices"].values()))
        counts = by_voice_pair.setdefault(voices, {"match": 0, "different": 0, "unsure": 0})
        counts[row["result"]] += 1
    mode = key.get("level_matching")
    if mode is not None and mode != LEVEL_MATCH_METHOD:
        raise ValueError("Unrecognized level-matching method in the key")
    return {
        "schema": schema, "pack": pack, "assessment": "human_review_required",
        "key_level_matching": mode,
        "by_voice_pair": [{"voices": list(voices), **counts}
                          for voices, counts in sorted(by_voice_pair.items())],
        "rounds": reviewed,
    }

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--key", required=True, type=Path)
    parser.add_argument("--results", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="New private JSON report")
    parser.add_argument("--voice-match", action="store_true", help="Review either local A/B/X voice-match form")
    args = parser.parse_args()
    try:
        review = pair_voice_matches if args.voice_match else pair_review
        report = review(load(args.key), load(args.results))
        with args.out.open("x", encoding="utf-8") as output:
            output.write(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    except (OSError, ValueError) as error:
        parser.exit(1, f"Listening review: {error}\n")


if __name__ == "__main__":
    main()
