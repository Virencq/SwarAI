# Milestone 1: when two phone readback checks disagree

**Decision:** multilingual Pocket TTS remains unselected. Its Roman service-lift readback result is judge-dependent, not an established synthesis omission. Indic Tiny's H749 digit order is also judge-dependent. The mixed-script Pocket H479 and Roman 50,000 are stronger candidates for a first native listening check because both recognizers missed the critical token. Agreement still isn't proof of the acoustic error.

## Method

This is a TTS diagnostic, not an STT integration or milestone advance. Used the existing phone and full-band waveforms without regenerating them. Verified all 16 Pocket phone hashes against the original run and all four Indic Tiny phone code hashes against the previous Shruti readback. Whisper-Hindi2Hinglish-Swift from [Oriserve](https://huggingface.co/Oriserve/Whisper-Hindi2Hinglish-Swift), third-party [CTranslate2 INT8 conversion at `8f50a88`](https://huggingface.co/TM420/sanketra-oriserve-swift-ct2/tree/8f50a88487a1d5ceb9e7b977cf86fa5049038c96), declares Apache-2.0. Verified each required file against its Git blob or LFS hash; model SHA-256 `223a6e80ea056a01a7bf748a44e7a1c11ab79601ce5f84720365aac38565b87f`. Ran fixed `faster-whisper==1.2.1` CPU INT8, two threads, 16 kHz mono float input, Hindi transcribe, beam 5, temperature 0, no hints, no preceding clip context, no VAD. Forced Hindi yields the publisher's Roman Hinglish output. Recognition timings, if used, are cloud only.

On both same-speaker human controls, Swift recovered four of four preselected English terms at each bandwidth, treating “multi level” and “multilevel” as equivalent. Literal matches without that normalization are three of four for control 0 and four of four for control 1 at each bandwidth. This calibration doesn't measure action polarity, amounts or reference numbers. The original Shruti result is still useful evidence, but does not override a second reliable reading of the same waveforms.

## Results that change the decision

| Existing audio | Shruti phone result | Swift phone result |
| --- | --- | --- |
| Pocket, Roman service-lift A/B | Both decision clauses absent from transcript | Both recovered: use now vs do not use; distinction also present full-band |
| Pocket, inspection order | Mixed after clear, mixed before approximate; Roman unclear | Mixed before/after both clear; Roman before still unclear |
| Pocket, Roman fee | Neither amount clear enough to pass | 15,000 clear; 50,000 not recovered, even full-band |
| Pocket, mixed H479 vs H749 | Digits present in both; H479 read as “its” | Same split, including full-band |
| Indic Tiny, four phone code clips | Both H749 cases read as H79 | H preserved and all three digits in order in all four; mixed H479 drops part of “reference code”, not the identifier |

Roman Pocket code tokens still come back as nearby English words, not a verified identifier. Do not make a frontend fix based on a single model's omission. No listening verdict, four-voice verification, factory result or runtime change. [Raw transcripts and clip checksums](evidence/tts_hinglish_swift_readback.json).
