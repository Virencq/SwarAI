"""Strict identifier readback: no partial digit credit and no inferred letter."""
import json
import re
import unicodedata
from collections import Counter

DIGITS = (
    ('zero','shoonya','shoony','shunya','shuny','शून्य','जीरो','ज़ीरो'),
    ('one','ek','एक'),
    ('two','do','दो'),
    ('three','teen','tin','तीन'),
    ('four','chaar','char','चार'),
    ('five','paanch','panch','पांच','पाँच'),
    ('six','chhe','chhah','chah','छह','छः','छे'),
    ('seven','saat','सात'),
    ('eight','aath','ath','आठ'),
    ('nine','nau','नौ'),
)
VALUE = {word: str(d) for d, words in enumerate(DIGITS) for word in words}
PREFIX = {'H': {'h','एच','aitch'}, 'P': {'p','पी','pee'}}
CUE = {'H': {'hotel','होटल'}, 'P': {'papa','पापा'}}

def score(text, expected, variant):
    text = ''.join(str(unicodedata.decimal(c)) if c.isdecimal() else c for c in text.lower())
    # Retain letter/mark pairs in Devanagari while treating punctuation as a boundary.
    text = ''.join(c if c.isalnum() or unicodedata.category(c).startswith('M') else ' ' for c in text)
    tokens = text.split()
    digits = []
    coded_letters = []
    cue = set()
    for tok in tokens:
        compact = re.fullmatch(r'([a-z])(\d{3})', tok)
        if compact:
            tok, suffix = compact.groups()
            digits.extend(suffix)
        if tok.isdecimal():
            digits.extend(tok)
        elif tok in VALUE:
            digits.append(VALUE[tok])
        elif tok in PREFIX['H']|PREFIX['P']:
            coded_letters.append(tok)
        elif tok in CUE['H']|CUE['P']:
            cue.add(tok)
    letter, rest = expected[0], expected[1:]
    if ''.join(digits) != rest or any(tok not in PREFIX[letter] for tok in coded_letters):
        return False, False
    literal = bool(coded_letters)
    return literal, literal or (variant == 'clarified' and bool(cue & CUE[letter]) and not bool(cue - CUE[letter]))

def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", help="JSON rows with code, variant, shruti, and swift")
    parser.add_argument("--out", help="Save rows and pass/fail fields")
    args = parser.parse_args()
    with open(args.input, encoding="utf-8") as inp:
        rows = json.load(inp)
    counts = Counter()
    totals = Counter(row["variant"] for row in rows)
    for row in rows:
        a = score(row["shruti"], row["code"], row["variant"])
        b = score(row["swift"], row["code"], row["variant"])
        row["both_literal"] = a[0] and b[0]
        row["both_with_cue"] = a[1] and b[1]
        for label in ("both_literal", "both_with_cue"):
            counts[row["variant"], label] += row[label]
    for variant, total in totals.items():
        print(f"{variant}: literal {counts[variant, 'both_literal']}/{total}; "
              f"with cue {counts[variant, 'both_with_cue']}/{total}")
    if args.out:
        with open(args.out, "w", encoding="utf-8") as out:
            json.dump(rows, out, ensure_ascii=False, indent=2)
            out.write("\n")


if __name__ == "__main__":
    main()
