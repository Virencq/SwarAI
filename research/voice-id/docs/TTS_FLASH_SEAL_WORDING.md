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

## Accept versus do not accept: two-voice phone check

At release-profile preview revision `4546acf`, Ahana and Nakul each generated two mixed-script instructions: do not accept a shipment if its seal is broken, and accept it if its seal is intact. Both used the same pinned Flash model and 8 kHz G.711 phone conversion. This follow-up changes both the seal condition and the negation; it does not isolate spelling or claim broader accuracy.

- Swift distinguished the intact/broken condition and retained a separate `mat` in both negative takes, but misread parts of “seal”, “shipment” or the accept verb in some takes.
- Whisper Tiny did not reliably reproduce the full negative instruction: one take merged words and one produced an unrelated English ending. The two judges therefore do not establish reliable preservation of the instruction.

[Exact prompts, audio hashes and diagnostic transcripts](evidence/tts_flash_seal_instruction_contrast.json). Use the pair for blind native listening before approving either voice for real shipment instructions. No automatic rewrite or default was changed; milestone 1 remains open.

## Dispatch rules with “if” and “unless”

Ahana rendered 12 new fictional warehouse instructions. The check held the
condition (an intact seal) constant and alternated the instructed action
(dispatch or hold). Hindi, Indian English and mixed-script Hinglish each
used compact and explicit two-branch wording.

- **Indian English:** Both offline decoders recovered “If the seal is intact,
  dispatch the parcel. Otherwise, hold it.” The corresponding compact
  “Do not dispatch unless the seal is intact” lost a clear *unless* in
  Whisper Tiny's transcript. For the opposite rule, the compact *if*
  instruction passed both transcript checks, and Tiny rendered *seal* as
  *CL* in the two-branch take. Two clauses were not a universal improvement.
- **Hindi and Hinglish:** No take yielded the complete seal condition and
  action in both transcripts. Several missed a word or one branch of the
  instruction. The logged model front end retained the exact input text in
  all 12 cases; the transcripts alone cannot tell us what a native listener
  would hear.

[Prompts, hashes, normalization and readbacks](evidence/tts_flash_conditional_dispatch.json)
are available for a blind human comparison. The 24 kHz WAVs came from the
local Rust preview and were checked through 8 kHz G.711 phone copies.
No automatic rewrite, default voice, or milestone status changed.
