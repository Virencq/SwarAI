"""Pair a completed offline listening form with its answer key for human review."""

import argparse
import json
from pathlib import Path
import re

from pack_flash_listening import digest
from smoke_flash_preview import CORPORA, DEFAULT_CORPUS, LINES, VOICES, prompt_for

CLIP_IDS = tuple(f"{group}{number}" for group in "ABC" for number in range(1, 5))
MAX_JSON = 64 * 1024


def load(path):
    with path.open("rb") as file:
        raw = file.read(MAX_JSON + 1)
    if len(raw) > MAX_JSON:
        raise ValueError(f"{path.name}: file is too large")
    return json.loads(raw)


def index_rows(rows, ids, label):
    if not isinstance(rows, list) or len(rows) != len(ids):
        raise ValueError(f"Expected exactly {len(ids)} {label}")
    indexed = {}
    for row in rows:
        row_id = row.get("id") if isinstance(row, dict) else None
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--key", required=True, type=Path)
    parser.add_argument("--results", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="New private JSON report")
    args = parser.parse_args()
    try:
        report = pair_review(load(args.key), load(args.results))
        with args.out.open("x", encoding="utf-8") as output:
            output.write(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    except (OSError, ValueError) as error:
        parser.exit(1, f"Listening review: {error}\n")


if __name__ == "__main__":
    main()
