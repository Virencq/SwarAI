# Four-Voice TTS Model Decision

Status: **candidate evaluation — no production model selected**

## Locked product voice library

SwarAI exposes exactly four selectable product voices:

| Product ID | Display name | Required character |
|---|---|---|
| `m1_male_natural` | Male Natural | Warm, conversational |
| `m2_male_professional` | Male Professional | Mature, clear, confident |
| `f1_female_natural` | Female Natural | Warm, friendly, conversational |
| `f2_female_professional` | Female Professional | Mature, polished, confident |

These are product-level identities, not assumptions about upstream speaker IDs. Each must map to a genuinely distinct upstream speaker/voice asset. Do not create four labels that alias two recordings.

All four must be evaluated for Hindi, Indian English and natural Hindi-English code-switching. Emotion/style controls are a shared conditioning layer and must not require one model per emotion.

## Hardware and runtime constraints

Primary deployment target: Ubuntu Server, Intel Core i5-7500U, 12 GB system RAM, SSD, CPU-only, initially 1–3 simultaneous calls.

- Rust owns the public API, orchestration, model lifecycle, resource limits and observability.
- Load only the selected voice asset/model at a time where the backend permits it.
- Do not load four independent model copies to expose four product choices.
- Keep model assets optional and separately installed; never download silently.
- No GPU, Docker or WSL requirement.
- Do not claim 1–3-call capacity until measured on the target machine.

## Candidate screening

### 1. Mithi Tiny — retain as current experimental baseline, not the four-voice solution

- Upstream documents approximately 13.2M parameters / 9.9 MB weights and two voices (Satvik and Charvi).
- Hindi and English are documented; native Hinglish code-switching is not.
- Current SwarAI adapter is a persistent worker process, but the current public API exposes only these two upstream voices.
- Its small footprint is attractive, but it cannot satisfy four genuinely distinct identities as currently packaged.

Decision: keep the existing adapter available as a lightweight baseline/fallback during evaluation. Do not alias its two voices into four product voices.

References:
- https://huggingface.co/Oomni/mithi-tiny
- https://github.com/Virencq/SwarAI/blob/feat/production-runtime-foundation/docs/MODEL_PACK_MITHI_TINY.md

### 2. Kokoro 82M — first candidate to evaluate

- Model family is approximately 82M parameters.
- The ONNX community package documents an int8 model around 92 MB and separate voice files, so only the required voice files need to be installed.
- A Rust inference implementation exists and documents offline CPU fallback, streaming, Windows/Linux/macOS support and Hindi voice support.
- The Rust implementation explicitly says it is only battle-tested with English; Hindi pronunciation and quality must therefore be treated as unverified.
- The four product identities must be mapped only after confirming the actual Hindi voice assets and listening to the same test corpus in all four.
- Review the exact model-weight, voice-asset, tokenizer, phonemizer and dependency licences independently before distribution.

Decision: **P0 pilot candidate** because the quantized model and separate voice assets offer a plausible low-footprint path to four identities. This is not an adoption or quality approval.

References:
- https://github.com/pguso/kokoro
- https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX

### 3. Supertonic 3 — second candidate / quality fallback

- The Rust wrapper documents CPU operation, Hindi among 31 languages, 10 speaker styles (five male and five female), and a model download around 401 MB.
- It can provide at least two male and two female upstream styles without duplicating the model.
- The model licence is BigScience OpenRAIL-M, not Apache-2.0; legal/use restrictions must be reviewed before commercial adoption.
- The larger model footprint makes it a fallback if Kokoro fails Hindi or Indian English quality tests.

Decision: **P1 evaluation fallback**, not the default lightweight choice.

References:
- https://github.com/DavidValin/supertonic3-tts
- https://huggingface.co/Supertone/supertonic-3

### 4. Veena — do not target the factory CPU host initially

- Public model information describes a 3B-parameter model with Hindi/English code-mixing and four voices.
- Its size is inconsistent with the current low-resource factory-server priority.

Decision: defer unless future hardware or a separately hosted inference tier makes it practical.

Reference:
- https://huggingface.co/maya-research/Veena

## Required pilot protocol

Evaluate Kokoro first, then Supertonic only if needed. Do not add either dependency or model assets to the production workspace until this gate is complete.

1. Verify upstream repository activity, exact release/commit, build requirements and Windows/Linux/macOS compatibility.
2. Verify licences for source, model weights, all four chosen voice files, phonemizer, tokenizer and runtime dependencies.
3. Confirm four distinct Hindi-capable male/female voice assets actually exist. Record their upstream IDs and checksums.
4. Generate the same Hindi, Indian English and Hinglish corpus for all four identities. Include names, dates, rupee amounts, acronyms and Neway medical-equipment vocabulary.
5. Have native speakers rate pronunciation, intelligibility, accent naturalness, identity distinction, warmth and telephone-band quality.
6. On the factory i5-7500U, measure model load time, idle RSS, peak RSS, CPU use, first-audio latency, real-time factor and sustained 1-call performance. Increase to 2 and 3 only after one-call stability is demonstrated.
7. Confirm that switching voices does not keep all four model/voice assets resident in memory. Record actual memory behaviour rather than assuming it.
8. Test shared emotion controls (neutral, friendly, happy, empathetic, confident, serious) and intensity 0–100. Prefer lightweight prosody controls; do not load separate emotion models.
9. Record the result and make an explicit adopt/pilot/reject decision before integrating.

## Release rule

No model is approved merely because its README claims CPU support or lists Hindi. SwarAI's four-voice product contract is fixed, but the model mapping remains evidence-driven. If no candidate meets all four-voice, language, licence and target-hardware gates, keep the TTS layer modular and report the blocker rather than shipping duplicate voices or overstating quality.

## Versioned evaluation fixture

The fixed comparison corpus is checked in at
[`tests/fixtures/tts_pilot_corpus.json`](../tests/fixtures/tts_pilot_corpus.json).
It contains 20 stable utterances: six Hindi, six Indian English and eight Hinglish (six Roman-script, two mixed Devanagari/Latin). That is 80 clips per four-voice candidate.
Every candidate and each of the four product voice slots must use the exact same
text. The fixture includes greetings, business follow-ups, dates, rupee amounts,
GST, acronyms, Neway OT-table terminology, and an empathetic response.

For each generated sample, retain the candidate/model version, upstream voice ID,
voice-asset SHA-256, generation settings and output file checksum. Native listeners
should rate intelligibility, pronunciation, Indian-accent naturalness, identity
distinction, telephone-band clarity, and prosody/pacing on a 1–5 scale. Do not
average away a severe pronunciation or intelligibility failure: report per-sample
scores and flag any sample rated 1 or 2 for manual review.

This fixture is a repeatability aid, not a quality result. No candidate has passed
the listening or target-hardware gates merely by being added to the fixture.

## Kokoro Hindi asset inventory — confirmed IDs, quality still unverified

The current ONNX Community v1.0 voice directory lists four Hindi voice assets:
- Female: `hf_alpha`, `hf_beta`
- Male: `hm_omega`, `hm_psi`

The Kokoro Rust project documents the `hf_` and `hm_` prefixes as Hindi female and male voices, and the four corresponding IDs are independently enumerated in Google's Kokoro voice documentation. This satisfies the *asset-count and gender-count screening gate* for the four product slots. It does not establish that the four voices sound sufficiently distinct or natural for Indian business calls.

Provisional mapping for the listening pilot only (not a final quality ranking):
- `f1_female_natural` → `hf_alpha`
- `f2_female_professional` → `hf_beta`
- `m1_male_natural` → `hm_omega`
- `m2_male_professional` → `hm_psi`

The pilot must be allowed to swap these mappings based on native-speaker ratings. Record the exact asset revision and SHA-256 values before adopting them. The ONNX Community model repository declares Apache-2.0; still preserve the model and voice-asset notices and audit the Rust runtime, G2P/phonemizer and all redistributed artifacts independently.

For the lightweight factory target, begin with the int8 `model_quantized.onnx` (documented at approximately 92 MB) and install only the four Hindi `.bin` voice assets. The Rust implementation also documents a larger fp16/int8 variant (~160 MB) and fp32 variant (~325 MB); do not bundle multiple model variants. Its default build includes an eSpeak NG native build path, while a leaner Misaki-only build is documented. Compare the lean build first, and only add eSpeak if Hindi/Hinglish pronunciation testing demonstrates a need.

References:
- https://github.com/pguso/kokoro
- https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/tree/main/voices
- https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX
- https://developers.google.cn/edge/mediapipe/solutions/audio/text_to_speech


## Rust product contract milestone

The shared Rust core now defines the four stable product IDs (m1_male_natural, m2_male_professional, f1_female_natural, f2_female_professional) and a provider-neutral SynthesisOptions / SpeechStyle value. Shared styles are neutral, friendly, happy, empathetic, confident and serious; intensity is 0–100. Pitch, pace, pause and emphasis are bounded numeric controls. These are request contracts only: the current HTTP route and Mithi adapter have not yet been wired to them, and the controls do not imply that the current model can render them.

The core contract intentionally does not assign upstream speaker IDs. The Kokoro mapping above remains a pilot proposal, not an approved production mapping. The pilot integration must keep one shared model session and verify actual voice asset residency and unloading behaviour. Existing Mithi remains limited to its two upstream voices; no aliasing to four product identities is permitted.

## Pilot report handoff

Keep the corpus text unchanged across candidates. For each clip, record `sample_id`, `product_voice_id`, `upstream_voice_id`, `model_revision`, `model_sha256`, `voice_asset_sha256`, `audio_sha256` and the generation settings. Save raw ratings per listener, language and clip. Include separate notes for skipped/repeated words and wrongly spoken names, dates, amounts and acronyms. Flag any intelligibility or pronunciation rating below 3 rather than hiding it in an average.

Record whether the runtime performs genuine language switching or a fallback. An English-only phonemizer, transliteration-only workaround, or a switch between duplicate voices does not pass this gate. Record the outcome and next step in [the release tracker](https://github.com/Virencq/SwarAI/issues/3). No model clears this gate until real candidate audio, licence evidence and a CPU-only factory smoke test are available.
