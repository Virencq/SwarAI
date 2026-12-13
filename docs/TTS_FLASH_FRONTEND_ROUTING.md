# Why writing Hindi in Latin letters does not select Hindi pronunciation

The pinned Flash word-to-sound trace confirms a concrete limitation before audio generation. Passing `hi` to the worker **does not send Roman Hindi to its Hindi pronunciation engine**. In all four Roman diagnostic lines, the whole Latin run went to the English grapheme-to-phoneme engine. In all four mixed-script counterparts, English words still went to English and only the Devanagari runs went to Hindi. The pure Hindi and pure Indian English controls each took the expected single route.

For example, **Packing se pehle advance jama kijiye** sent `se pehle` through English and produced the engine notation `sˈi pˈAᵊl`. **Packing से पहले advance जमा कीजिए** sent `से पहले` through Hindi and produced `seː pˈʌhəlˌeː`. In both versions `Packing` and `advance` retained the same English phonemes. That helps explain why the [phone readback](TTS_FLASH_DEALER_PAYMENTS.md) recovered the ordering cue from mixed script but not the Roman version. It is not a human listening result, and it does not prove all pronunciations that the voice model ultimately renders.

The “Main power on mat kijiye” control illustrates a separate risk: `Main power on` must stay English while Hindi `मत कीजिए` carries the instruction. A blanket rule sending all Latin words through Hindi would not preserve that distinction. In these ten inputs the frontend word and phoneme-group counts matched; this does not establish that the encoder understood meaning or that an automated language classifier is safe.

## Local reproduction

Use the same pinned asset folder and Python environment as the [Flash setup](FLASH_LOCAL_PREVIEW.md):

```sh
python tools/check_flash_frontend_routing.py --assets ./.flash-assets
```

The fixed diagnostic checks the manifest, traces normalization and pronunciation routing, then prints its JSON. It does not instantiate the speech model or generate audio; the voice weights are read only for integrity checks. Two development runs returned [identical traces](evidence/flash_frontend_routing.json). No runtime code, defaults or API behavior changed. Keep Roman-only Hinglish disabled and do not add automatic transliteration based on these cases. Milestone 1 is still open.
