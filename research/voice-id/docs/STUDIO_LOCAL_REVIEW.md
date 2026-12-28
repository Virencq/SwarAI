# Local Studio review

Run from the repository workspace with a current stable Rust toolchain:

```sh
cargo run --locked -p swarai-api
```

Open `http://127.0.0.1:8787/` (unless `SWARAI_BIND` is overridden). No frontend install, external asset server, or desktop build is needed.

The development branch uses the four-slot product speech contract. The Studio enables generation only when `/health` reports a compatible provider. Mithi Tiny can be configured as the existing experimental engine but does not implement the four-slot contract; it is not silently substituted. The same Studio can run the opt-in [local Flash preview](FLASH_LOCAL_PREVIEW.md), with a separate endpoint and no claim of production readiness. See the [phone-band holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) for known quality gaps. No production voice is selected.

- Confirm that the text editor, four voice cards, language selection and both workspaces are visible on desktop and mobile. If a compatible TTS engine is configured, generate a WAV and try playback and download. The playback rate is preview-only; download stays unchanged.
- The transcription tab retains the browser controls for microphone and WAV upload. A successful upload in a browser UI smoke with a stubbed API does not verify real recognition or microphone hardware. Use localhost or HTTPS and a permitted microphone for the real check.

Optional test for frontend contributors: with Python Playwright and Chromium available, run `python tools/smoke_studio.py`. Set `SWARAI_CHROMIUM` if Chromium is installed outside Playwright. It launches a temporary loopback mock, exercising the readiness gate, speech request, playback rate, WAV download, error states, and STT upload at 1440, 390 and 320 CSS pixels. It does not use models, a microphone, or external services.
