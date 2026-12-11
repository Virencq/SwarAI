# Milestone 1: multilingual Pocket TTS phone probe

> Follow-up: [an independent Hinglish readback](TTS_HINGLISH_JUDGE_DISAGREEMENT.md) recovered both Roman service-lift instructions from these exact WAVs. The finding below records Shruti, not an established audio omission. The candidate remains unselected.

**Decision:** do not select this checkpoint. In a one-voice diagnostic, direct Roman Hinglish readback lost both service-lift instructions. Mixed-script readback had a stronger result but did not preserve the complete reference code in both cases. This is diagnostic ASR evidence, not native listening or proof of an acoustic error.

## Reproduction

- [Thanushttk/pocket-tts-multilingual, revision `80c7f28`](https://huggingface.co/Thanushttk/pocket-tts-multilingual/tree/80c7f2835138c62750d76a93d4333c5c5bb6a754): public community six-layer FlowLM + Mimi, 438,033,312-byte safetensors, CC BY 4.0 model tag. SHA-256 checked against publisher LFS: weights `0b30651a2efc229386076c85e241ded3059d9257652b86572a1a16e7550be09f`, tokenizer `7cdecfa73a9476e4ef7c009ceacfa1d461bbcbc23b185113879855cde23be9cf`. Unmodified pinned config SHA-256 `80788a8610630185fc4d83769bdfac52c4c5ec39d46134726ee1f3599a48973b`. The publisher's reported error rates exclude code mixing.
- Used the model-card example reference: Alba MacKenna's [Casual recording published by Kyutai](https://huggingface.co/kyutai/tts-voices/blob/323332d33f997de8394f24a193e1a76df720e01a/alba-mackenna/casual.wav), described by [Kyutai](https://huggingface.co/kyutai/tts-voices) as CC BY 4.0. Verified reference SHA-256 `46264e83cb99115c3d210260e029117566d9c64f20266d10daa78107759ede3e`. It is a diagnostic reference only, not a proposed Indian production voice.
- CPU-only offline, `pocket-tts==3.1.0`, `torch==2.8.0+cpu`, 2 intra-op / 1 inter-op threads, float32, default 24 kHz output, 0.3 temperature, 1 decode step, seed 0 per clip. Loaded the local config with `TTSModel.load_model`, built the reference state once, and passed original inputs with `copy_state=True` per request. No application-side rewriting. Direct SentencePiece encoding had zero unknown pieces in either script (211 total mixed pieces, 258 Roman).
- All 16 cases from [untuned phone holdout](../tests/fixtures/tts_phone_meaning_holdout.json), blob `7c55ae39becb6f5f322706dcfe7f43f1aef23e54`. WAV → 8 kHz mono G.711 μ-law → 16 kHz decoding for Shruti ONNX 4-bit, [revision `77a3b4c`](https://huggingface.co/udgamlabs/Shruti-ONNX/tree/77a3b4cdb7e3c80e7ba4dc814853c8474788df97), Hindi forced, 5 beams, no hints. Same recognizer/settings as the Indic Tiny probe.
- On the shared cloud AMD EPYC 9V74: model load 0.86 s excluding reference conditioning; each complete render 1.24–2.61 s for 3.12–6.80 s of WAV; RTF 0.36–0.41 (median 0.38); peak process RSS 1,194,224 KiB (about 1.14 GiB), synthesis process only. Single request at a time. No first-audio timing, repeated-seed stability check or i5 measurements.

## Phone readback

Mixed inputs preserved both service-lift instructions and both amounts. After was clear; before read back as an approximate wording. Digits for both mixed codes were recovered in order, but H479 lost the H. Both Roman inputs dropped the instruction clause from the readback, not merely the word for negation. Roman fee/code readback was not reliable enough to count as correct.

| Holdout case | Shruti readback |
| --- | --- |
| inspection_sequence-mixed-a | side inspection के पहली भेजिए |
| inspection_sequence-mixed-b | side inspection के बाद भेजिए |
| inspection_sequence-roman-a | साइड इंस्पेक्शन की पीहल भी जाएँ |
| inspection_sequence-roman-b | site inspection keybad भी जाएँ |
| installation_window-mixed-a | यह service लिफ्ट अभी इस्तेमाल कीजिए installation टीम ऊपर इंतजार कर रही है |
| installation_window-mixed-b | इस सर्विस लिफ्ट अभी इस्तेमाल मत कीजिए installation टीम ऊपर इंतजार कर रही है |
| installation_window-roman-a | इंस्टलेशन टीम पर इंटेजार कार रहा है |
| installation_window-roman-b | इन स्टेलेशन टीम अपर इंतजार कार रहा है |
| job_reference-mixed-a | demo booking के लिए reference code its चार सात नौ है |
| job_reference-mixed-b | demo booking के लिए reference code h सात चार नौ है |
| job_reference-roman-a | demo booking की lie reference code ही chair sat no hay |
| job_reference-roman-b | demo booking की lie reference code he sat chair no hay |
| service_fee-mixed-a | यह service visit की कुल फी पंद्रह हजार रुपये है |
| service_fee-mixed-b | यह service visit की कुल fee पचास हजार रुपये है |
| service_fee-roman-a | service visit की को फीपैण्ड्रा हजार रुपये है |
| service_fee-roman-b | service visit की को fee patches हजार रूपये है |

This separates speed from usability: a compact, public, CPU-oriented checkpoint can be fast and still fail a decision-bearing Roman input. The card doesn't supply a verified four-voice Indian roster, and this probe does not test accent or verify commercial rights for any production voice. No runtime integration or model promotion; Milestone 1 stays open.
