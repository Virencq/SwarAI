# Milestone 1: independent Hinglish readback for the phone pilot

This is a TTS quality diagnostic only. It does not install an STT backend, select a voice or advance the milestone.

## Control before comparison

Used [Udgam Labs' Hindi Shruti-ONNX](https://huggingface.co/udgamlabs/Shruti-ONNX/tree/77a3b4cdb7e3c80e7ba4dc814853c8474788df97/hi/onnx), Apache-2.0 as declared, with checksum-verified local files and package. CPU only, two threads, forced Hindi (the bilingual model can still emit English), beam 5, no vocabulary hints or loop trimming. Both judges saw the existing files with mono 16 kHz input; phone-band files had already gone through 8 kHz G.711.

Before testing either model, required at least three of four preselected English terms in each of two existing human controls at each bandwidth. Shruti scored 4/4 and 4/4 at phone bandwidth, 3/4 and 4/4 full-band. The original Whisper-small readback looped on control 0 and translated much of control 1 into English. The controls come from the same speaker, have technical rather than dispatch vocabulary, and contain no negative instruction. They establish a limited check for mixed-script keyword recovery, **not** a general detector of negation or a held-out evaluation of this recognizer.

## Existing phone renders, unchanged

| Model | English terms recovered by Shruti at phone bandwidth | Negation readback |
| --- | --- | --- |
| DviTTS-Nano Ananya | Neither of the packing or pickup payload phrases in any of the four clips. | Both judges recovered the packing negative. Whisper recovered pickup `मत` but Shruti omitted the whole action at phone bandwidth; it did recover it full-band. |
| Mithi Flash Ahana | `packing list` on both packing clips, but not the complete `spare kit`; both `return label` and `pickup` on both pickup clips. | Both judges recovered the pickup negative but not an intact packing negative at phone bandwidth. No positive control was read back with `मत`. |

The independent readback makes it less likely that forced-Hindi recognition alone explains every missing English phrase. It also shows why a single recognizer cannot certify that a word was spoken correctly. For example, the Flash phone pickup was read back more completely by Shruti than the same full-band render. Do not infer a codec improvement from this.

[Raw outputs and checksums](evidence/tts_bilingual_readback_calibration.json). No model passed the four-voice, language, native-listening or factory gates. Retain Flash as the better **limited** comparison for mixed-script vocabulary; don't retune on these two pairs. Use a new, untouched phone-band holdout for critical phrase retention if testing a materially different licensed candidate or frontend.
