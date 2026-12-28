# Flash preview: asset and dependency review

**Engineering status: local evaluation only. Do not bundle or redistribute the Flash Python environment or voice weights as an approved SwarAI release.** This is an inventory and a review checklist, not legal advice or clearance. The developer build uses separately acquired artifacts; that does not, by itself, determine the obligations for a commercial distribution or clear voice rights.

## Model, voice assets and speaker provenance

- The [publisher's model card](https://huggingface.co/Oomni/mithi-v2-flash) declares Apache-2.0 for Flash code and model and describes commercial use. The SwarAI preview checks the pinned revision `1fc0dd68496a2483508ec764d310146c41ff90be`, including its README, LICENSE, runner, weights, encoder and combined voice tensor file, against the [asset manifest](../tests/fixtures/tts_mithi_flash_assets.json).
- Ahana, Vaidehi, Anirban and Nakul are separate entries in the checked tensor file, not separate licensed downloads. The pinned README credits Maya2-native, Kokoro-82M, indic-bert, Misaki and eSpeak NG. It does not list individual recording sources, speaker consent terms or any voice-specific commercial rights evidence for these four presets. This is an evidence gap, not a finding that consent is missing. Preserve upstream terms and credits, and obtain review of recording/voice rights before commercial approval.
- The published licence and matching SHA-256 do not establish language quality, accent or voice distinction. These remain part of the listening gate.

### Public upstream evidence checked 12 December 2026

| Evidence | What it establishes | What it does not establish |
| --- | --- | --- |
| [Oomni maintainer reply on the Flash repository](https://huggingface.co/Oomni/mithi-v2-flash/discussions/3) | The maintainer says **Siddhant** was built using synthetic clips generated with the built-in Siddhant voice in Maya2-native, not new recordings made by Oomni. The maintainer says it cannot confirm the upstream speaker-consent scope for that preset. | Siddhant is not a SwarAI candidate. The reply does not confirm the same lineage or terms for Ahana, Vaidehi, Anirban or Nakul. |
| [Maya2-native model card](https://huggingface.co/maya-research/maya2-native#voices) and [training-data description](https://huggingface.co/maya-research/maya2-native#training-data-and-procedure) | Maya lists all four matching names as built-in synthetic personas and describes the built-in personas as using synthetic and licensed voice data. It does not publicly identify the underlying datasets. | The name match and general disclosure do not identify the exact upstream asset/revision or the permissions used to produce each Flash preset. |
| [Maya Research terms, “Voices and likeness”](https://www.mayaresearch.ai/terms/#voices-and-likeness) | Maya makes a general consent statement about voices it supplies. The terms say they apply to its API, other services and websites. | This is not a preset-specific statement covering Flash's derived assets, independently hosted commercial calls, or further distribution of its voice tensors. |

### Service output and open checkpoints are separate sources

The [Maya hosted-service terms](https://www.mayaresearch.ai/terms/#using-the-services) permit some commercial output uses but restrict using service output to develop a competing speech model. The [open Maya2-native model card](https://huggingface.co/maya-research/maya2-native#license) separately declares an Apache-2.0 model licence and names its upstream component licences. Do not use the hosted service to generate training data for SwarAI. Neither source, nor the names shared by the two projects, proves how Ahana, Vaidehi, Anirban and Nakul in **this Flash checkpoint** were obtained or which agreement applied. The [Flash public discussions](https://huggingface.co/Oomni/mithi-v2-flash/discussions) did not add a preset-specific confirmation for these four on Dec 13. Keep evaluating the pinned preview locally; paid use of its voices and distribution of its files remain separate approval questions.

**Practical decision:** keep all four evaluation-only. For each candidate, record the Flash preset and pinned revision, the publisher-confirmed upstream source or exact checkpoint, and written coverage for the proposed use: synthetic output in disclosed paid calls, local customer hosting, and distribution of weights only if the release will bundle them. Preserve the applicable notices separately. The public evidence above is stronger than a licence badge alone, but is not clearance or a finding of absent consent. Direct Maya2-native is not a verified fallback for the target i5: its [published performance measurements](https://huggingface.co/maya-research/maya2-native#hardware-and-memory) describe a GPU configuration, not this CPU.

## What the CPU preview actually installs

The [local inventory](evidence/tts_flash_python_inventory.json) resolves the declared dependencies of the documented preview roots, including `misaki[en]` and the installed English spaCy model, using the exact Linux x86-64 Python 3.12.16 environment that ran the original synthesis tests. It records 94 installed packages in the declared closure. Both runs returned identical versions, active dependency requirements, licence metadata and selected file hashes. It is not a complete software bill of materials for a final product.

| Component | Observed in preview | Before shipping any bundled release |
| --- | --- | --- |
| eSpeak NG | The wheel `espeakng-loader==0.2.4` supplied a library reporting eSpeak NG 1.52.0 and 364 data files. Three library filenames match the same SHA-256; no licence field/classifier or licence file was listed in this wheel's installed record. [Upstream eSpeak NG](https://github.com/espeak-ng/espeak-ng) declares GPL-3.0-or-later. [Loader metadata discussion](https://github.com/thewh1teagle/espeakng-loader/pull/9). | Reconcile the exact wheel's binary/data and its corresponding source, licences and notices. Do not infer redistribution rights from the loader metadata. |
| Phonemizer | [`phonemizer-fork==3.3.2`](https://pypi.org/project/phonemizer-fork/3.3.2/) declares GPLv3-or-later and ships a licence file. It is separate from the Flash model. | Audit the proposed distribution and how it links or interacts with this stack; do not assume a Python subprocess resolves licence obligations. |
| WAV writing | [SoundFile](https://github.com/bastibe/python-soundfile) declares BSD-3-Clause for the wrapper. The wheel's loaded libsndfile reported 1.2.2, and the project documents libsndfile as LGPL. The wheel contains its own `COPYING` and a separate copy of the wrapper licence. | Trace the bundled library and its build/codec dependencies, and retain applicable notices and corresponding source information. |
| Python and native dependency closure | PyTorch CPU, Transformers, SentencePiece, tokenizers, the spaCy model and other dependencies. The Torch wheel also contains a checksummed `libgomp.so.1`; some other installed records do not include licence files. | Validate the exact target wheels, built-in libraries and notices rather than copying licence labels from package metadata. Audit Rust/Cargo and OS components if included in a future distribution. |

The current development branch does not contain these model weights, wheels or native libraries. FFmpeg is used separately by optional tests, not by the Flash worker; it would need its own inventory if included in an installer.

To regenerate a metadata and selected-artifact inventory in the tested preview environment:

```sh
python tools/inventory_flash_runtime.py --out flash-python-inventory.json
```

**Remaining release work:** line up speaker provenance review for the selected presets, identify the precise customer-facing distribution (source-only plus separate acquisition, or a bundled installer), and review its exact dependency/licence/source deliverables. Do not publish an installer, advertise commercial clearance or select the production roster from this audit.

## Preview dependency update

A registry audit of the earlier Linux preview flagged Transformers 5.0.0,
filelock 4.2.4 and setuptools 78.1.0. The setup now pins
[Transformers 5.10.1](https://pypi.org/project/transformers/5.10.1/) (the
5.10.0 wheel was yanked), [filelock 4.6.0](https://pypi.org/project/filelock/4.6.0/)
and [setuptools 84.2.1](https://pypi.org/project/setuptools/84.2.1/).
The rescan returned no known advisories for the 94 installed packages it
could check. It skipped the CPU Torch build and the direct spaCy model wheel;
neither is cleared by this result. This does not audit Rust, OS packages,
bundled native libraries or licensing.

With the model files, CPU Torch and prompts unchanged, the old and new
environments generated [the same 12 WAVs byte for byte](evidence/tts_flash_dependency_update.json)
on Linux. This does not establish native Windows readiness, naturalness,
factory CPU performance or commercial voice provenance.


## Newer CPU Torch candidate

The scanner skipped the exact `2.8.0+cpu` wheel, so a follow-up looked up
the base package versions separately. It returned nine advisory entries
for `2.8.0` (including duplicate records) and none for `2.13.0` in this
lookup. This does not determine whether an individual advisory applies
to the pinned Flash workflow, nor does it clear the CPU wheel or its
bundled libraries. Keep the preview on loopback with the pinned assets;
do not load arbitrary models or make it a public service.

[The CPU-only candidate wheel](https://download.pytorch.org/whl/cpu/torch/)
ran all 12 reference prompts on Linux with no other packages changed.
All WAV frame counts matched, but none of the WAVs were byte-identical;
the largest difference was 31 on the signed 16-bit PCM scale. The local
Chromium check passed. In this single replay the warm complete-WAV median
rose from 2.479 s to 2.814 s. That is not live latency, an audibility result,
or a factory benchmark. [Comparison data](evidence/tts_flash_cpu_torch_candidate.json).

The reference pin remains unchanged pending comparison on the target CPU.
For an isolated comparison only, follow the normal Flash setup in a fresh
environment and replace its Torch install with
`python -m pip install --index-url https://download.pytorch.org/whl/cpu 'torch==2.13.0+cpu'`.
Do not use the optional Linux constraints file for this alternate run:
it pins the reference Torch build. Use the same model and prompts. A
Windows x64 wheel exists for Python 3.12; native execution was not tested.
