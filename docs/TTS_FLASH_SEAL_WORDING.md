# Flash diagnostic: the package acceptance condition

The [sentence comparison](TTS_FLASH_SENTENCE_PAIRS.md) produced an automated reversal on one joined Hinglish sample. This run isolated the **same closing sentence** and compared two manually written alternatives across Ahana, Vaidehi, Anirban and Nakul. This is an offline diagnostic, not a user-text rewrite or a voice acceptance result.

| Candidate | Text | What the offline readbacks showed |
|---|---|---|
| Original wording | अगर seal टूटी हो तो box accept मत कीजिए। | Both retained the negated action in the isolated takes; both often wrote the object as “CL” and damage as “2T/2D.” |
| Spell the object in Devanagari | अगर सील टूटी हो तो box accept मत कीजिए। | Both returned a seal/seel reading on 3/4 voices. Vaidehi still did not. Ahana's isolated take preserved the object, broken condition and refusal in both; other takes did not meet that strict comparison. |
| Affirmative condition | सिर्फ़ वही box लीजिए जिसकी सील सही सलामत हो। | Neither decoder reliably recovered the whole rule on all four. Swift retained the complete cue on Anirban and Nakul; Tiny garbled the condition in multiple voices. Not a uniform replacement. |

**Context matters for the readback.** For Vaidehi and Nakul the isolated original WAV had exactly the same SHA-256 as the final sentence sent separately in the prior paragraph experiment. Tiny recognized refusal when Vaidehi's sentence was decoded alone, despite giving an accept instruction on the joined paragraph audio. That is evidence of a decoder/context effect on the same generated sentence, not evidence that Flash changed the words. It still does not establish what a person hears over the phone.

**What to listen to next:** Ahana with the Devanagari object spelling is the best candidate of these three wordings for a blind human check. Keep the original control and read both as phone-band audio. Do not enable substitution, sentence splitting or production voice selection on these results.

Rendered 12 complete 24 kHz WAVs through the local Rust route at two threads, converted to 8 kHz G.711 and decoded locally by the same pinned Swift and Whisper Tiny versions as the previous experiment. [Evidence and exact hashes](evidence/tts_flash_seal_wording.json) record the inputs, transcripts, waveforms' hashes and context comparison. No audio, model files, i5 timing claim or milestone credit is included.
