# Mithi v2 Flash phone-band screen

**Milestone 1 remains open.** A 3.125-second dispatch clip is the next optional native-listening candidate. This is not production model selection or factory performance evidence.

We rendered the two fixed Neway lines (quotation and dispatch), each in its mixed-script and pronunciation-spelling forms, using the Ahana preset of [Mithi v2 Flash](https://huggingface.co/Oomni/mithi-v2-flash/tree/1fc0dd68496a2483508ec764d310146c41ff90be). The seeded CPU pilot exposed ten preset IDs; it exercised only one. On the cloud host, the four full WAVs took 1.57–3.23 seconds each at two threads. Neither the i5-7500U nor Rust service integration was tested.

- The **dispatch/phonetic-spelling/G.711** take recovered the check, battery backup, and “before dispatch” in local Whisper-base readback. A second local Whisper-small diagnostic recovered the same clause and terms approximately. The original mixed-script take was read back as “before the display,” so this does not establish reliable original-input behavior.
- The quotation still had errors or ambiguity on the Hindi closing clause or the borrowed terms. Do not promote the spelling adjustment to general production text handling.
- Human control: we ran the same recognizer on two public Hinglish tutorial reads with supplied transcripts. Whisper-base repeated fragments instead of transcribing the first human row and partly translated/paraphrased the second. Whisper-small improved the first phone-band control but still altered some English terms. A failed auto readback alone cannot veto a voice. A successful readback cannot establish naturalness either.

The [control dataset](https://huggingface.co/datasets/agarwalayushi/hinglish) lists CC BY 4.0; this check used default/train rows 0 and 1 locally only. No control recordings are bundled. The [evidence](evidence/tts_flash_phone_pilot.json) records row IDs, checksums, settings and diagnostic outputs for the synthetic samples. Control records summarize behavior instead of reproducing their transcripts.

## Reproduce

Acquire only the files from the pinned [Flash asset manifest](../tests/fixtures/tts_mithi_flash_assets.json). Use the upstream pilot dependencies in a separate Python environment, with CPU PyTorch, spaCy's English model and FFmpeg already installed. The validation run used PyTorch 2.8.0+cpu, Transformers 5.0.0, Misaki 0.9.4 and phonemizer-fork 3.3.2. Nothing is added to the SwarAI service. Use a new output directory:

```sh
HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OMP_NUM_THREADS=2 MKL_NUM_THREADS=2 \
  python tools/tts_mithi_flash_probe.py --assets ~/mithi-flash --out ~/flash-phone-check
```

The script checks all locked assets before importing the official runner. All four WAVs and four G.711 counterparts reproduced byte-for-byte with the same settings in this environment. This remains one preset on two lines. Native listening, clear original-input behavior, four distinct approved product voices, licensing inventory and factory-host proof are still required.
