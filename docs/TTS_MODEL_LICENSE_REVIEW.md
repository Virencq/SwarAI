# TTS Model and Asset Licence Review

Review date: 2026-12-10

Status: **screening only; no new TTS model or voice assets approved for redistribution**.

This document separates a repository/model-card licence declaration from a complete commercial redistribution clearance. A model card is not a substitute for auditing every runtime, phonemizer, tokenizer, voice file and transitive package that SwarAI actually ships.

## Mithi Tiny baseline

Source: https://huggingface.co/Oomni/mithi-tiny

The upstream model card declares Apache-2.0 for Mithi code and weights, explicitly permits commercial use, and describes a 13.2M-parameter package with approximately 9.9 MB of compressed weights. It lists Hindi and English among 11 languages, but only two voices: Satvik (male) and Charvi (female).

The model card lists Maya2-native (Apache-2.0), Kokoro-82M (Apache-2.0), indic-bert (MIT), Maya text normaliser (Apache-2.0), and Misaki (Apache-2.0) as components. It also states that packages installed through requirements keep their own licences.

Decision: retain as the small experimental baseline only. It cannot satisfy four genuinely distinct product voices as currently packaged. Do not alias Satvik/Charvi into four product identities. Before redistribution, preserve the upstream LICENSE and notices and generate a version-specific inventory of the exact Python environment and all transitive dependencies.

## Kokoro base model

Source: https://huggingface.co/hexgrad/Kokoro-82M

The upstream model card declares Apache-2.0 for the published model weights. The current card metadata identifies the language as English. Therefore that declaration does **not** establish Hindi, Indian English or Hinglish capability for the base model.

The model card also describes its training-data provenance and references audio with multiple upstream licence types. Those disclosures should be retained in the compliance file; an Apache-2.0 weight declaration should not be interpreted as a blanket relicensing of third-party training audio or every separately distributed voice asset.

Decision: do not adopt the base model alone as evidence of Hindi support.

## ONNX Community Kokoro candidate and Hindi voice files

Candidate repository: https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX

The project decision record identifies four Hindi-labelled voice asset IDs in this candidate inventory: hf_alpha, hf_beta, hm_omega and hm_psi. The upstream candidate is described as Apache-2.0 in its repository metadata. The base model card above, however, lists English as its language metadata; Hindi voice-file names or gender prefixes alone do not prove correct Hindi phonemisation, intelligibility, or Indian-accent quality.

The [pilot asset manifest](../tests/fixtures/tts_kokoro_pilot_assets.json) pins the exact upstream revision and records SHA-256 values for the int8 model and all four voice files. The five downloaded files matched upstream LFS metadata in a local check. This verifies artifact identity only. Independent voice-file rights review and the complete tokenizer/phonemizer/runtime dependency inventory remain unapproved. The four IDs remain pilot candidates only. Do not bundle or redistribute these files yet.

Before adoption, record:
1. The checked-in immutable revision and SHA-256 inventory, updated and reverified if any artifact changes.
2. The licence and notices at that exact revision, including whether the voice files are covered by the repository licence.
3. The exact Rust runtime, ONNX Runtime build, G2P/phonemizer, tokenizer and text-normalisation dependency versions and licences.
4. Any native build dependency (including eSpeak NG, if enabled) and its licence obligations.
5. A reproducible build configuration with unused GPU execution providers excluded.
6. Native-speaker evaluation for every voice in Hindi, Indian English and code-switched Hinglish.

## Release decision

- Mithi Tiny: Apache-2.0 model/code claim documented upstream; two-voice limitation blocks the four-voice product.
- Kokoro base: Apache-2.0 model-weight declaration documented upstream; language metadata is English, so it is not by itself evidence of Hindi capability.
- ONNX Community Kokoro: candidate only; individual voice-file terms, complete dependency audit and language-quality validation remain release gates.
- No candidate is approved for production redistribution by this review.

The final release inventory must be generated from the exact artifacts actually shipped, not copied from a model card. Legal review remains necessary where third-party data, voice likeness/publicity rights, or additional licence obligations are unclear.
