# One-line TTS quality check

Milestone 1 remains open. The first listening batch did not earn approval. Do not expand to 80 clips or wire a candidate into the Rust API before one short Neway line passes a listening check.

The [fixture](../tests/fixtures/tts_one_line_quality_gate.json) fixes the intended meaning: the OT table quotation has been sent on WhatsApp. The Roman, mixed-script and Devanagari spellings differ only in how the same words are written for a synthesizer. In a product, keep user-visible text unchanged. The manually written pronunciation version is a diagnostic, not a general Roman-Hindi converter and not a substitution policy for arbitrary input.

## What changed on the same sentence

| Candidate and input | Automatic speech readback | Cloud full-WAV time |
| --- | --- | ---: |
| Supertonic F1, Roman Hinglish, `na` | Hindi clause read back garbled; auto mode chose English | 1.214 s |
| Supertonic F1, mixed script, `na` | Multiple key terms and the clause did not read back cleanly | 1.153 s |
| Supertonic F1, mixed script, `hi` | Key terms recovered, but the closing verb was still joined or distorted in readback | 1.234 s |
| Supertonic F1, written-to-be-spoken Devanagari, `hi` | OT table, quotation, WhatsApp and the intended closing clause were recovered | 1.111 s |
| Mithi v1 Edge Ahana, mixed script, `hi` | Key terms recovered; closing verb joined or distorted in readback | 2.50 s |
| Mithi v1 Edge Ahana, written-to-be-spoken Devanagari, `hi` | Readback lost or distorted table, quotation and the clause | 2.41 s |

The independent local multilingual Whisper-base diagnostic emitted some Hindi words in Urdu script; compare meaning and spoken terms, not the script of the recognizer output. Automatic readback is a useful regression signal, not a measure of accent, warmth, naturalness, or a proof of an actual TTS mispronunciation. In particular, the model-specific effect of spelling is not universal. Results cover one speaker per model and one utterance, not the 20-text corpus, Indian-English quality, or the 2 male + 2 female release gate.

Supertonic uses the existing pinned five-step CPU pilot with one inference thread. Mithi is the separately acquired official [Mithi v1 Edge](https://huggingface.co/Oomni/mithi-v1-edge/tree/7daa03162a35644293950c8db367d9690e9552ee) on PyTorch 2.8.0+cpu, two threads, not an API integration. Do not use these unbalanced cloud timings as a formal speed comparison or estimate for the i5-7500U. No model assets, recognizer, or new dependencies are included in SwarAI.

For the Mithi diagnostic, use the upstream runner and dependency instructions at that exact revision. Put the mixed or spoken input from the fixture into `--text`:

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 python run.py \
  --device cpu --threads 2 --lang hi --voice ahana --text "$LINE" --out clip.wav
```

The [raw evidence](evidence/tts_one_line_quality.json) preserves the exact input variants, file checksums, per-mode readbacks and Mithi asset checksums. Next: keep the best single line as a listening candidate and try a second unseen Neway line before generalizing any normalization. Fall back to the original text on ambiguity; do not force an English name, identifier, currency, or acronym through a guessed transliteration. No production model decision or STT work yet.
