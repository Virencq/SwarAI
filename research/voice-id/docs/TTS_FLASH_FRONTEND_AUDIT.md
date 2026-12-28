# Flash pronunciation audit

**Milestone 1 remains open.** This is a developer diagnostic for the pinned
[Mithi Flash revision](https://huggingface.co/Oomni/mithi-v2-flash/tree/1fc0dd68496a2483508ec764d310146c41ff90be),
not a change to user input, routing, or model selection.

- Both Roman Hinglish lines hit the English pronunciation path as one continuous
  Latin run, even with `lang=hi`. In the dispatch line, the English converter
  renders `se` like “see” and `pehle` like “pail”. A Hindi voice ID or language
  selector alone cannot fix this.
- The mixed-script versions send Devanagari to the Hindi path and keep the
  Latin words on the English path. The English pronunciation of `dispatch`
  survives into the model's input phones; the earlier “display” phone
  readback is not explained by deleting the word in normalization. The
  phonetic-spelling input changes the phones on the borrowed words, so it
  is a distinct pronunciation trial, not a general fix.
- None of the nine audit cases hit the runner's word/phone-count fallback.
  Matching counts only means the runner uses word context, not necessarily
  that every group aligns correctly.
- `en-IN` affects the text normalizer, not the accent of the English
  pronunciation path. The pinned environment's eSpeak voice list did not
  include an `en-in` backend, so that is not a drop-in alternative here.
  The amount/date text normalized to “twenty one March” and “one lakh
  twenty five thousand rupees”; output pronunciation still needs validation.

Do not patch isolated spellings or silently convert all Latin words to Hindi.
A candidate capable of Roman Hinglish needs to distinguish Hindi and English
within Latin text, or accept explicit word-level pronunciation while keeping a
coherent voice. Require unseen sentences containing names, amounts, and dates.

## Reproduce

Use the [same pinned assets and diagnostic environment](TTS_FLASH_PHONE_PILOT.md)
as the phone-band pilot. To trace the pronunciation frontend without running
the acoustic model:

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  python tools/tts_flash_frontend_audit.py \
  --assets ~/mithi-flash --out ~/flash-frontend.json
```

The [trace evidence](evidence/tts_flash_frontend_audit.json) includes input,
normalized text, pronunciation dispatch and phones. The report repeated
byte-for-byte with the pinned environment. It is not a listening test.

## Amount and date: one additional audio check

The same pinned `Mithi.synthesize` on CPU (two Torch threads, Vaidehi,
`lang="en"`, seed 101) rendered the exact `english-amount-date` fixture
from the trace. We applied the same 300–3,400 Hz / 8 kHz mono G.711 conversion
as the phone pilot.

Whisper-small (same model and revision as the roster pilot, forced English)
retained the date in both versions but read “one lock 25,000 rupees” instead
of “one lakh twenty five thousand rupees.” It could be a recognizer error;
it does not establish a synthesis error or a clean reading of the amount.
Before approval, a listener needs to confirm they heard ₹1,25,000 without
knowing the intended value.

- Full WAV SHA-256: `9241a48328ebd22f3e0f8861aaa1a45bed93acfa601f2d649f90ec2ba4a5238f`
- G.711 WAV SHA-256: `e2e08be965acbec0065c8ccafad650042ccb4eadee09d0f5ae075a7a2cf78e49`
