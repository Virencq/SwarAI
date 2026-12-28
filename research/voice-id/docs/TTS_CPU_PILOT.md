# First matched CPU TTS pilot

Status: **Milestone 1 open. Supertonic 3 moves to listening review first; no production model selected.**

This is a four-text diagnostic, not a final quality or factory-server benchmark. It used the same corpus texts for Hindi, English, Roman Hinglish and mixed Devanagari/Latin Hinglish. It also rendered the Hindi greeting in two female and two male styles for both candidates. Text was not rewritten to favor either model. Audio checks verified duration, finite amplitude and non-silence, not native pronunciation.

| Model / pilot frontend | WAVs | Model + configuration + four styles | Peak process RSS | Median full-WAV time / audio duration |
| --- | ---: | ---: | ---: | ---: |
| Kokoro int8; explicit Hindi eSpeak, British-English fallback, script spans for mixed-script | 7 | 94.45 MB | 546 MiB | 1.161 |
| Supertonic 3; official Unicode frontend; five steps, speed 1.05 | 9 | 399.50 MB | 660 MiB | 0.279 |

Local cloud Linux, CPU-only ONNX Runtime 1.21.0, one intra-op and one inter-op thread, one session set per model, sequential synthesis. The matched median uses the first female style and one result per text; Supertonic's two extra WAVs compare its explicitly Hindi-tagged variant against its language-agnostic fallback. These are full-WAV measurements, not streaming time-to-first-audio, Rust API latency or performance on the factory i5. Peak RSS includes the Python process and runtime. Different sample rates, frontend settings and quality levels limit the comparison.

Kokoro's Roman-Hinglish text still exhibits English pronunciation substitutions, and its English fallback is not Indian English. Supertonic's `na` tag merely removes a specific language hint; it is not evidence for natural code-switching or Indian accent. Native listeners need to flag skipped words, malformed names and Hindi/English switching before using the full 20-text corpus. Distinct WAV digests for the four styles are not perceptual distinctness.

## Reproduce without production changes

Use a Linux Python 3.11+ venv. Install local evaluation dependencies: `numpy==2.3.5 onnxruntime==1.21.0 phonemizer==3.3.0 espeakng-loader==0.2.4`. No API key, app changes, GitHub Actions or implicit model downloads are involved.

The [asset manifest](../tests/fixtures/tts_local_ab_assets.json) identifies the exact Hugging Face repository, commit and relative paths for each file. Keep the relative layout beneath two separate folders, `kokoro/` and `super/`, within one working directory. Fetch the pinned upstream source URL in the manifest as `super_helper.py` in that same directory. The runner checks the file size and SHA-256 of the model files and the SHA-256 of the helper before execution. It does not import that source when verifying only. The model and voice assets are not bundled in SwarAI.

From the repository root, with the evaluation environment active:

```bash
python tools/tts_local_ab.py kokoro --workdir ~/swar-pilot --verify-only
python tools/tts_local_ab.py super --workdir ~/swar-pilot --verify-only
python tools/tts_local_ab.py kokoro --workdir ~/swar-pilot --out ~/swar-pilot/results-kokoro
python tools/tts_local_ab.py super --workdir ~/swar-pilot --out ~/swar-pilot/results-super
```

Choose new output directories. Each contains the diagnostic clips and a report with clip digests and timing. The archive's [model licence](https://huggingface.co/supertone-oss-archive/supertonic-3/blob/aafc6e32416a594460b32413efc49d7fe4ce6d46/LICENSE) includes downstream use restrictions and terms for hosting and distribution. This is a pilot asset lock, not commercial redistribution approval. Continue the proof in [the release tracker](https://github.com/Virencq/SwarAI/issues/3).
