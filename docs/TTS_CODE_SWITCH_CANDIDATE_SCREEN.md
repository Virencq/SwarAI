# Milestone 1: code-switched and CPU TTS candidate screen

Reviewed 2026-12-11 UTC. This is a release preflight, not an acoustic or factory benchmark. No runtime, voice catalogue or acceptance status changed.

## IndicF5 fine-tunes: one checkpoint, not two independent trials

Hugging Face's public model API reported the same Git LFS object for both `model.safetensors` files: **1,348,431,976 bytes**, SHA-256 `de6350f93982ebd9764fb20bd327e41eb1c5ab2a068e00d6de4392891ac488b7`. This is published metadata, not a checksum of downloaded weights. The repositories have different inference and packaging files.

| Source | Revision | Preflight finding |
| --- | --- | --- |
| [Tharshan code-switch fine-tune](https://huggingface.co/Tharshan/indicf5_hindi-english_code_switch/tree/fb6c08203e1f159960a75c7c70bd46a8fe25d5b9) | `fb6c08203e1f159960a75c7c70bd46a8fe25d5b9` | One explicitly Hindi-English reference among ten listed; the author reports dropped/garbled words on pure English. |
| [Saravanan Ravi fine-tune](https://huggingface.co/Saravananravi/indicf5-hinglish/tree/22c46e5a5cf6e5225709399e8565711377a6a746) | `22c46e5a5cf6e5225709399e8565711377a6a746` | No bundled voice roster; the model card recommends CUDA. |

Both declare Apache-2.0 and cite [OpenSLR-104](https://www.openslr.org/104/), whose source speech is CC BY-SA 4.0. The repository tags do not settle the separate questions of training-data obligations or permission to use a reference voice. Do not claim the dataset license automatically attaches to weights, or assume redistribution clearance. No reference was used and no weights were downloaded. With unverified references and a known pure-English failure, defer this family as a production candidate.

## Other candidates and stop rules

- [DviTTS-Nano, pinned release](https://huggingface.co/prakharkhatri/dvitts-nano/tree/64d8dc359770a59ec46cbc1a1d2e19390119330f) declares Apache-2.0 and ships x86 CPU ONNX artifacts. Its [voice index](https://huggingface.co/prakharkhatri/dvitts-nano/blob/64d8dc359770a59ec46cbc1a1d2e19390119330f/voices/index.json) declares two female (Ananya, Kavya) and two male (Arjun, Rohan) Hindi presets, from Rasa and IndicVoices-R under CC BY 4.0. The distinct English preset group is sourced from LibriTTS-R, not labelled Indian English. In the [pinned runner](https://huggingface.co/prakharkhatri/dvitts-nano/blob/64d8dc359770a59ec46cbc1a1d2e19390119330f/dvitts_onnx.py), switching between Indic and English drops the first-stage voice prompt with the default cross-language handling. The author cautions that voice identity is weak in this path. Fully Roman text is inferred as English by script. This is a potential **acoustic comparator for mixed-script negation only**; the roster does not prove four same-identity bilingual voices. Do not integrate based on the preset count.
- [Jugnu Pocket TTS Lite](https://huggingface.co/altslate/jugnu-pocket-tts/tree/939a8f3875c876102be403d71f301e5f1b22b24c) has a gated model repository, no shipped voice roster in the API listing and a reference-audio path. Its publisher explicitly says no Roman Hindi support and no Indian-accented English in the training mix. Do not accept gates or clone speakers for this pilot.
- [Dhee Indic F5](https://huggingface.co/dheeyantra/dhee-indic-f5) and [Phonon's Hindi release](https://huggingface.co/blog/phonon-15-languages) are non-commercial as published. [Veena](https://huggingface.co/maya-research/Veena/tree/8b770f9e69e6b35ef320d4cd70a99a4ab6dd022f) has four named presets, but its publisher requires a GPU for real-time or near-real-time inference. [Maya 2 Native](https://huggingface.co/maya-research/maya2-native) documents a CUDA reference runtime with a 9.2 GB loading peak plus CUDA context. Neither GPU benchmark substitutes for a CPU-only factory result.

## Bounded DviTTS mixed-script pilot

The local run verified all 16 fetched files against their pinned upstream Git blob or LFS hashes before running the inspected CPU-only Python runner. Ananya (publisher's built-in preset, not a new clone), seed 0, forced Hindi, two threads; ONNX stage 1, x86 FP32 decoder and watermark, VAD on. Same four complete sentences as the joined controls of the [previous pilot](TTS_SCRIPT_BOUNDARY_PILOT.md). Recordings stayed local; the [evidence JSON](evidence/tts_dvitts_nano_phone_probe.json) contains hashes, config, raw automatic readback and timing.

- Across both full-band and 8 kHz G.711, Whisper-small's forced-Hindi readback retained exact `मत` in both negative controls and produced none in the two positives. All eight WAV hashes matched on repeat.
- The same readback did not recover the expected English payload in any of the four phone-band clips: `packing list / spare kit` or `return label / pickup`. Full-band did not restore those terms to readable form under this judge. Forced-Hindi ASR cannot establish whether the words were absent, garbled, or transcribed incorrectly; it also cannot establish accent, naturalness or speaker identity.
- AMD EPYC 9V74 cloud: initial load 1.28 s; 2.18–2.53 s to render 2.82–3.58 s of speech; peak process RSS 813 MiB, fetched asset set 343 MB. None are factory-host latency or RAM figures.

**Disposition:** keep as a comparison only. No model selected and no four-voice test, rollout, or new sample request. The next narrow step is to calibrate one independent Hinglish-aware readback judge on the existing human controls before applying it to these files; a second automatic vote cannot replace native listening. Retain Milestone 1 as open.
