# Flash phone-band dispatch wording check

**Milestone 1 remains open.** This is a controlled check of the dispatch word that was misread in the [real distinct-prompt run](TTS_FLASH_MEANING_V1.md). It does not rewrite user text or approve a general pronunciation fix.

The pinned Flash worker rendered six scripts with all four candidates, neutral pace, seed 101 and two CPU threads. The Latin and Devanagari versions change only the spelling of the dispatch word. The separate Hindi paraphrase changes the action wording and is not the same controlled comparison. The instructions intentionally include both “only after checking” and “do not dispatch before checking.”

| Form | Dispatch after checking | Do not dispatch before checking |
| --- | --- | --- |
| Latin | Battery backup check के बाद ही dispatch करिए। | Battery backup check से पहले dispatch मत करिए। |
| Devanagari spelling | Battery backup check के बाद ही डिस्पैच करिए। | Battery backup check से पहले डिस्पैच मत करिए। |
| Hindi paraphrase | Battery backup check के बाद ही माल भेजिए। | Battery backup check से पहले माल मत भेजिए। |

All 24 complete 24 kHz WAVs and corresponding 8 kHz 300–3,400 Hz G.711 μ-law playback WAVs were hash-verified. The new Ahana Latin “after” clip matched the previous run byte-for-byte. The two separately trained recognizers used the same phone audio, reconverted to 16 kHz mono for recognition, on CPU, forced Hindi, beam 5 and no preceding context. See the pinned revisions, selected artefact digests and exact transcripts in the [evidence](evidence/tts_flash_dispatch_spelling.json).

## What improved, and what did not

| Form | Swift action-word hits | Whisper Tiny action-word hits | Both heard the action word |
| --- | ---: | ---: | ---: |
| Latin dispatch | 0/8 | 5/8 | 0/8 |
| Devanagari dispatch | 8/8 | 7/8 | 7/8 |
| Hindi paraphrase | 8/8 | 1/8 | 1/8 |

The action-word check accepts standard variants such as “despatch” or “डिस्पैच”; for the paraphrase it checks the Hindi verb for “send.” It does not grade the entire sentence. Swift retained the expected ordering and polarity cues on all 24 reads. Whisper Tiny reliably recovered neither the “after” phrase nor most “before” and negation cues, so dual recognition of the action word is **not** proof that the full instruction survives. Swift also wrote “Baadri” for the initial battery word on the spelled Nakul “before” clip. These observations may reflect synthesis, recognition or both.

**Decision:** use the Devanagari spelling as a manual comparison candidate in blind listening, not as an automatic substitution. Have listeners say which action was ordered, when it should happen, and whether the sentence forbids it before the check. Keep Roman-only Hinglish blocked and do not approve any voice from this result. To re-render, enter the six exact strings in [local Flash Studio](FLASH_LOCAL_PREVIEW.md) with Hinglish selected and use each candidate voice at neutral pace. No release or factory inference claim.


## Follow-up in a near-limit Studio paragraph

Using Ahana, I rendered the two earlier 300-character packing paragraphs with only `dispatch` changed to `डिस्पैच`. The original Latin phone WAVs were reused byte-for-byte and both versions were decoded as 8 kHz G.711. Swift's recognizable “before dispatch” cue improved from 0/2 to 2/2; Whisper Tiny recovered it in 2/2 for either spelling. Both texts still had ambiguous words elsewhere, including the seal and reference code. The final packing-slip colour was not part of this score.

This gives another reason to try the manual spelling in blind listening, not to change text automatically or trust a long script in calls. [Four readbacks, inputs and hashes](evidence/tts_flash_dispatch_long_script.json). No gate changed.
