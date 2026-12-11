# Milestone 1: fresh meaning-preservation holdout

Use [the fixture](../tests/fixtures/tts_phone_meaning_holdout.json) only after freezing a materially changed candidate or frontend and its exact assets. It is an engineering set held out from **SwarAI tuning**, not proof of absence from a pretrained model’s training data. It covers four meaning contrasts (negation, event order, amount, reference code) in mixed-script and Roman Hinglish. Its 16 normalized inputs are unique and do not appear verbatim in the general pilot, dispatch, quotation or Roman transliteration fixtures. No fixture audio has been rendered yet.

1. Record original text, actual synthesis text, voice, model and preprocessing revision. Fix these before scoring; do not hand-spell mispronounced words and then score the same line again.
2. Generate with the same text and settings across candidate voices. Use full-band and 8 kHz G.711 audio, with stable filenames and hashes.
3. Hide the text and expected answer for the first listening pass. Ask the listener what action, order, amount or code they heard. In a second pass capture naturalness, accent, pronunciation and whether all four voice identities remain distinct. Mark ambiguous responses as unclear instead of crediting them. Automatic readback can prioritize clips; agreement cannot certify meaning or naturalness.
4. A wrong or unclear critical item fails this diagnostic. Passing merely permits the broader multilingual corpus, native acceptance and CPU-only factory smoke. No gate is waived, and this fixture does not change runtime.

## Screened alternative: syntts

[Browser code snapshot](https://github.com/harrrshall/syntts/tree/37fc96437968e06c686380d92b48c1ccf8fe310a) declares four fixed voices and shows a WASM fallback in addition to WebGPU. That is not an Intel factory benchmark. The [ONNX model listing](https://huggingface.co/api/models/harrrshall/syntts-webgpu?blobs=true) reported revision `5fc65b4d651cc904abe82382cea2872c27d949c3`, two ONNX files totaling 396,136,247 bytes, and no license card metadata. A pinned partial-file request returned HTTP 401; no weights were obtained.

The publisher's [89.96M checkpoint card](https://huggingface.co/harrrshall/xtts-hinglish-90m) shows the same roster and architecture dimensions, describes XTTS-v2 lineage, and is marked disabled. The author's [syntts training repository](https://github.com/harrrshall/xtts-v2-hinglish-synthetic) refers to CPML/non-commercial for the original checkpoint; the [parent license](https://huggingface.co/coqui/XTTS-v2/blob/main/LICENSE.txt) is not a commercial grant. The identical roster and dimensions suggest lineage, not independently verified equivalence of weight artifacts. Do not use a browser cache or mirror to obtain disabled artifacts, assume commercial rights from ONNX conversion, or adopt the voices without provenance. `rumik-oss-1` separately publishes [CC BY-NC 4.0 weights](https://huggingface.co/rumik-ai/rumik-oss-1), so it is not a candidate for commercial production as published.

Status: keep Milestone 1 open; no new sample sent and no production model selected.
