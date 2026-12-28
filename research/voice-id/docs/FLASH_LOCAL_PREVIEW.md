# Test the four Flash voices locally

This is a **Milestone 1 evaluation build**, not the production speech engine. It exposes four candidates in the browser: Ahana, Vaidehi, Anirban and Nakul. It runs on CPU through the Rust API and one persistent, local Python model worker. See the [asset and dependency review](TTS_FLASH_ASSET_REVIEW.md) before considering redistribution.

Use Hindi in Devanagari, Indian English in Latin script, or Hinglish with both scripts. The preview does not rewrite scripts, detect language automatically or accept Roman-only Hinglish in Hinglish mode. It accepts up to 300 characters and default neutral speech only. Studio counts the text it actually sends, without leading or trailing spaces and newlines. For manually written Hinglish, keep English terms in Latin script and write the Hindi words in Devanagari (for example, `se pehle` → `से पहले`). Playback speed in Studio changes only browser playback, not the WAV. Changing the script, language or voice clears the old download; generate again to get the current version. **Check critical words, before/after, amounts and codes yourself.** See the [phone-band holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) for known misreads. Do not route calls or production traffic to the preview.

For dispatch instructions, write `नहीं भेजना` or use unambiguous English.
The preview stops `nahi bhejna` and `nahin bhejna` without editing the
draft. In a [phone-band check](evidence/tts_flash_dispatch_negation.json),
the Roman spellings were read back inconsistently. The two offline
recognizers agreed on the English controls, but not on all corrected
Hinglish clips. This is a preview safeguard, not a listening sign-off.

For an Indian English rule with `unless`, compare the compact line with
explicit `if … otherwise …` wording and listen to both. In one
[dispatch check](TTS_FLASH_SEAL_WORDING.md#dispatch-rules-with-if-and-unless),
both offline transcripts recovered the explicit dispatch rule; neither
form was consistently clearer for all rules or languages.

## Setup on Ubuntu

Start in the repository root on `feat/voice-id-api-boundary` with stable Rust and Python 3.12 (the baseline used to verify this build). The packages and weights are downloaded once. The English pronunciation pipeline is pinned to the [spaCy 3.8.0 wheel and its published checksum](https://github.com/explosion/spacy-models/releases/tag/en_core_web_sm-3.8.0). Use a new model directory; no model or executable is downloaded by the inference worker.

```sh
python3.12 -m venv .venv-flash
. .venv-flash/bin/activate
python -m pip install --index-url https://download.pytorch.org/whl/cpu 'torch==2.8.0'
python -m pip install -r runtime/requirements-flash-preview.txt

hf download Oomni/mithi-v2-flash \
  LICENSE README.md config.json run.py decoder.safetensors writer.safetensors voices.safetensors \
  indic_encoder/config.json indic_encoder/model.safetensors indic_encoder/spiece.model indic_encoder/old2new.npy \
  --revision 1fc0dd68496a2483508ec764d310146c41ff90be --local-dir "$PWD/.flash-assets"

unset SWARAI_MITHI_DIR
export SWARAI_PYTHON="$PWD/.venv-flash/bin/python"
export SWARAI_FLASH_PREVIEW_DIR="$PWD/.flash-assets"
export SWARAI_BIND=127.0.0.1:8787
cargo run --release --locked -p swarai-api
```

Keep the server on loopback; it refuses external binds with Flash enabled. Do not expose it through a proxy. The legacy Mithi Tiny engine and Flash preview are mutually exclusive. If you already have the exact files and a compatible Python environment, use their paths instead of downloading again.

The Rust server starts its Python speech worker in UTF-8 mode for both the request pipes and file paths. This keeps Hindi text and WAV paths with Devanagari or spaces working even when the parent shell uses a legacy encoding. Verified with real Flash synthesis on Linux under an ASCII locale; native Windows synthesis is still unverified.

### Match the reference Linux environment (optional)

Use these constraints for result comparisons on **Linux x86_64 with Python 3.12**, not Windows. The normal setup above pins the main packages but leaves some of their dependencies free to change. If comparing against the reference results, use a **fresh** virtual environment and replace the two install commands above with:

```sh
constraints=runtime/constraints-flash-linux-x64-py312.txt
python -m pip install -c "$constraints" --index-url https://download.pytorch.org/whl/cpu 'torch==2.8.0+cpu'
python -m pip install -c "$constraints" -r runtime/requirements-flash-preview.txt
python -m pip check
```

The reference uses Python 3.12.16 and 95 package versions, including the 2.8.0 CPU Torch build. Use a fresh preview environment if yours still has Transformers 5.0.0, then run `python -m pip check` and the [synthesis smoke check](#repeatable-evidence). The patched package pins were checked with the same Flash weights and produced [identical WAVs for the 12 reference prompts](evidence/tts_flash_dependency_update.json). These are version constraints, not a wheel hash lock, commercial distribution approval, or a different engine. If a CPU-only package cannot be installed, keep that run separate rather than silently changing versions. To compare versions of an existing local install, run `python tools/inventory_flash_runtime.py --out flash-python-inventory.json` with the test environment active.

A [fresh Linux virtual-environment replay](evidence/flash_fresh_linux_setup.json) matched all 95 constraints and passed `pip check`, the real runtime check and all 12 Rust preview WAV requests. It reused the package download cache and the checksum-verified model directory. This verifies the pinned install and runtime on the development Linux machine, not a first download, factory timing or Windows synthesis.

## Setup on Windows x64 (PowerShell)

Use the [64-bit Python 3.12 launcher](https://docs.python.org/3.12/using/windows.html) and a working Rust/MSVC toolchain. Use 3.12 even if a newer Python is your default. These steps don't require changing PowerShell's execution policy or installing a desktop app. The dependency resolver succeeded for Windows x64 and the asset path check covers Windows separators, but native Windows synthesis is not yet verified. Use normal pip installation; a wheels-only policy would exclude dependencies such as docopt.

```powershell
py -3.12 -m venv .venv-flash
if ($LASTEXITCODE -ne 0) { throw 'Install 64-bit Python 3.12 first.' }
$python = (Resolve-Path '.\.venv-flash\Scripts\python.exe').Path
& $python -c 'import sys; assert sys.version_info[:2] == (3, 12) and sys.maxsize > 2**32'
if ($LASTEXITCODE -ne 0) { throw 'Use 64-bit Python 3.12 for the preview.' }

& $python -m pip install --index-url https://download.pytorch.org/whl/cpu 'torch==2.8.0'
if ($LASTEXITCODE -ne 0) { throw 'CPU Torch installation failed.' }
& $python -m pip install -r runtime/requirements-flash-preview.txt
if ($LASTEXITCODE -ne 0) { throw 'Flash Python dependencies did not install.' }

$localAssets = Join-Path (Get-Location).Path '.flash-assets'
$modelArguments = @(
  'download', 'Oomni/mithi-v2-flash',
  'LICENSE', 'README.md', 'config.json', 'run.py', 'decoder.safetensors',
  'writer.safetensors', 'voices.safetensors', 'indic_encoder/config.json',
  'indic_encoder/model.safetensors', 'indic_encoder/spiece.model', 'indic_encoder/old2new.npy',
  '--revision', '1fc0dd68496a2483508ec764d310146c41ff90be', '--local-dir', $localAssets
)
& .\.venv-flash\Scripts\hf.exe @modelArguments
if ($LASTEXITCODE -ne 0) { throw 'The pinned Flash download failed.' }

Remove-Item Env:SWARAI_MITHI_DIR -ErrorAction SilentlyContinue
$env:SWARAI_PYTHON = $python
$env:SWARAI_FLASH_PREVIEW_DIR = $localAssets
$env:SWARAI_BIND = '127.0.0.1:8787'
cargo run --release --locked -p swarai-api
```

If a correct pinned pack and environment already exist, reuse their paths. The above uses the [published Windows CPU wheel](https://download.pytorch.org/whl/cpu/torch/) and the same checksum-verified Flash pack as Ubuntu; it does not switch to Tiny or enable production mode.


## Check an existing model folder before starting

If setup fails or you want to reuse a model folder, you can verify it without installing Torch, starting inference or contacting a server. Run from the repository root:

```sh
python3.12 runtime/mithi_flash_worker.py --check-assets ./.flash-assets
```

On PowerShell, use `py -3.12 runtime/mithi_flash_worker.py --check-assets .\.flash-assets`. Use your actual asset path if it differs. The check names missing files and reports byte-size or SHA-256 mismatches. A passing check confirms only the downloaded model files; it does not verify the Python dependencies or synthesis. The worker rechecks the same files when it starts.

### If assets pass but the preview still won't start

Use the **same Python executable as the Rust server**. This checks the pinned assets again, loads the real CPU model with all four candidate presets, and tries pronunciation on one fixed Hindi, Indian English and mixed-script Hinglish line. That last step also exercises dependencies the model first loads when it needs to pronounce a word. The ordinary preview worker runs the same three short pronunciation checks once before accepting requests, so a broken language path fails during worker startup. It exits without starting the server, reading requests or generating a WAV.

Ubuntu, after setting the environment variables above:

```sh
"$SWARAI_PYTHON" runtime/mithi_flash_worker.py --check-runtime "$SWARAI_FLASH_PREVIEW_DIR"
```

PowerShell:

```powershell
& $env:SWARAI_PYTHON runtime/mithi_flash_worker.py --check-runtime $env:SWARAI_FLASH_PREVIEW_DIR
```

If it fails, the terminal shows the startup error. If it passes, use the Studio or the smoke test to verify actual audio generation. The pronunciation check only verifies that each line produces pronunciation data without an error. It is not a voice-quality test, full synthesis check, or hardware benchmark.

## First voice check

Open **http://127.0.0.1:8787/** and confirm **Local Flash preview · Not for production**. Click **Try Hinglish**, select Ahana, then **Generate speech**. Note whether the battery check is clearly **before dispatch**. Listen to the same WAV at 1.00× and 1.08×; that setting changes playback only. Try the same line with Vaidehi, Anirban and Nakul if you have time.

If it feels slow, separate two things: **WAV ready in … s** is the browser's wait for the complete WAV, not how slowly the voice speaks. Note that number on the first Ahana request, then repeat the same request once and note the new number. The first request loads and checksum-verifies the [pinned assets](../tests/fixtures/tts_mithi_flash_assets.json), so it can be slower. If you'd rather give just one line of feedback, share which word or instruction sounded wrong, which pace sounded better and the first/repeated wait. This is an initial screen, not voice acceptance or a streaming benchmark.

If Studio says **Could not start the Flash preview** (HTTP 503, `flash_preview_startup_failed`), the API is reachable but the preview worker did not signal readiness. Check that `SWARAI_PYTHON` points to the Python 3.12 environment above, that its pinned dependencies are installed, and that the model folders are intact. The server terminal contains the detailed cause; it is not echoed in the browser. Restart the server if you change its environment variables. In the existing browser tab use **Engine information → Check engine again**. This preserves your script, updates which engine is available, and removes audio from a different engine. A failure after worker startup still reports a synthesis error (HTTP 502).

If Studio reports a local synthesis error, that request does not create a new WAV download. A retained WAV for the same unchanged inputs is labelled **Previous take**; changing the script, language or voice removes it. An incomplete or invalid worker response retires that worker; retrying starts a fresh one without restarting the browser or Rust server. If the error repeats, check the server log and the pinned Python/model setup rather than repeatedly retrying.

For exact appointment times in Indian English, try **five minutes past six in the morning**
rather than `06:05` or **six oh five**. On Ahana, the Flash text normalizer read `06:05`
as **six five** and `16:05` as **sixteen five**. Two offline recognizers agreed on both
tested **minutes past** examples, but disagreed on the **oh** wording. For Hindi and
Hinglish, state the daypart explicitly and listen back before using a time.
[See the 14-clip phone-band check](evidence/tts_flash_clock_minutes.json).
Studio shows this tip for Indian English phrases such as **at 16:05**. It stays
advisory: the script and Generate speech button are unchanged. The wording is
not a guarantee.

For stock codes, distinguish **the letter O, as in orange** from **the digit zero**,
then say each remaining digit. In a [15-clip Ahana check](evidence/tts_flash_letter_o_vs_zero.json),
Flash read `O10` as **O ten** (or **ओ दस**) and automatic readback often lost the code.
Both offline recognizers recovered the explicit Indian English examples; Hindi and
Hinglish were less consistent. The Indian English Studio suggests spelling out a
short code beginning with O or 0 after **stock code**. This is a tip only: the
script and Generate speech stay unchanged, and ordinary numbers are not flagged.
Listen back to critical codes. These clips are not a native listening pass.

## Repeatable evidence

In a second terminal, run from the repository root:

```sh
python3 tools/smoke_flash_preview.py --out ./flash-local-review
```

On Windows, use `py -3.12 tools/smoke_flash_preview.py --out ./flash-local-review` in that second terminal.

This makes 12 local synthesis requests (all four voices in each language), checks WAV format and verifies that the preview does not enable the production endpoint. The smoke runner and phone-band listening pack reject constant audio, including silence and a fixed nonzero signal. The smoke runner also rejects identical PCM anywhere across the 12 samples, even if WAV metadata differs. Varying samples still do not prove that speech is intelligible. The folder contains WAVs and timing/SHA-256 in `report.json`. That file is written only after all 12 complete WAVs, the preview-only health flags and the negative endpoint checks pass. If the tool fails, use a fresh output folder for the retry. Restart the server and run the smoke test before generating anything in Studio to measure cold load. The tool separates the first observed request from the median of the next 11. These times are for complete WAV downloads, not first playable audio or call latency. Waveform differences do not prove the voices sound distinct; a good sample does not certify all pronunciations. If you can share just the report and which voices or phrases sounded wrong, that is enough for the next pass. STT and microphone status are unchanged.

### Compare startup and the same request again

After restarting the API, run this **before clicking Generate in Studio**:

```sh
python3 tools/smoke_flash_preview.py --timing-only --out ./flash-timing-review
```

On Ubuntu, add `--linux-api-pid "$api_pid"` if you started the binary as shown in [the Linux resource check](#measure-process-usage-on-ubuntu). This rejects a warm Flash worker and writes `linux-footprint.json` for those same two requests, without generating or writing a listening pack. The RAM figures are each process's lifetime peak, not a combined peak.

On Windows substitute `py -3.12` for `python3`. With the standard corpus this times Ahana reading the same Hindi line twice, back to back. The two complete-download times and the test machine's CPU model (when available), OS and architecture are in `repeat-first.json`. The script does not record your hostname or username. This saves just the timing result, with no WAVs or listening manifest. Use `--repeat-first` instead if you want the full 12-WAV listening matrix and timing in one run. The second time is useful for comparing a loaded worker with the first request. It does not measure playback speed, streaming or phone latency. This only measures startup if nobody else has generated audio since the restart.

## Blind listening pass

Once the smoke test has produced `./flash-local-review/report.json` and its WAVs, build a scorecard with FFmpeg installed:

```sh
python3 tools/pack_flash_listening.py --smoke ./flash-local-review --out ./flash-native-review
```

Open `flash-native-review/listen.html` directly in a browser. No server, sign-in or internet connection is needed for listening. Give the listener only the HTML, not `key.json`. All 12 existing samples are checked against their smoke hashes, converted through 8 kHz G.711 μ-law and embedded. The pack builder and reviewer reject byte-identical phone clips anywhere in the pack, including across languages. Different audio bytes alone do not prove different speakers. Each language is one set; voice order is shuffled separately in each set. The page keeps the script and voice names out of view and downloads the completed results locally. If a clip is not intelligible, write “unclear” rather than guessing.

Keep the original `key.json` for this pack. After the listener finishes, pair it with `swarai-listening-results.json` by their matching `pack` ID. Share those two files and the smoke `report.json` for interpretation; do not open the key before listening. To compare the notes with the prompts without mixing up packs, generate a private review file:

```sh
python3 tools/review_flash_listening.py --key ./flash-native-review/key.json \
  --results ./swarai-listening-results.json --out ./flash-listening-review.json
```

The tool checks the pack ID and that all 12 ratings and three distinctness answers are present. It pairs what the listener heard with the expected text, but does not grade pronunciation or choose a voice. For Windows use `py -3.12` instead of `python3`. Keep the output private: it includes listener notes and the key. Later clips in a set repeat the same text, so treat their readback as a comparison, not independent evidence of comprehension.

This is an initial phone-band screen, not acceptance: it excludes Roman-only inputs and does not cover the full pronunciation, amount and identifier contrasts. Use the [fixed phone holdout](TTS_FLASH_FOUR_VOICE_PHONE_HOLDOUT.md) for the more demanding test.

## Different-line meaning check

After the comparison pack, use a fresh set of 12 clips:

```sh
python3 tools/smoke_flash_preview.py --corpus meaning-v1 --out ./flash-meaning-wavs
python3 tools/pack_flash_listening.py --smoke ./flash-meaning-wavs --out ./flash-meaning-review
```

On Windows, use `py -3.12` for both commands. Give the listener only `flash-meaning-review/listen.html`. In this pack, each clip uses a different fixed prompt, so another voice cannot reveal the exact sentence. Ask the listener to write down the instruction before moving on. After downloading the results, pair them with the matching `flash-meaning-review/key.json` as above. Compare each clip's `heard` and `expected` fields manually, with particular attention to amounts, quantities, the reference code and words that reverse the meaning. Do not treat this as an A/B comparison of pronunciations: each prompt is spoken by only one voice. The standard pack is better for comparing the voices on identical text.

See the [real-model development CPU run](TTS_FLASH_MEANING_V1.md) for example readback results and known weak words. The [dispatch wording check](TTS_FLASH_DISPATCH_SPELLING.md) found a more legible action word on these clips, but does not clear the full instruction. This check covers Hindi, Indian English and mixed-script Hinglish, not Roman-only Hinglish. It adds listening evidence, not a production pass or a factory performance benchmark.

### Follow-up delivery check

Use a fresh, different set if the listener has already seen the first meaning pack or if you want to check the exact [seal wording candidate](TTS_FLASH_SEAL_WORDING.md) alongside delivery timing, quantities, prices and an identifier without showing the answers:

```sh
python3 tools/smoke_flash_preview.py --corpus delivery-v2 --out ./flash-delivery-wavs
python3 tools/pack_flash_listening.py --smoke ./flash-delivery-wavs --out ./flash-delivery-review
```

Open or forward only `flash-delivery-review/listen.html`. On Windows, substitute `py -3.12` for `python3`. Pair results with the key from **this** pack, not the comparison or meaning-v1 key. It contains one different line per voice per mode; note the actual instruction before moving on. No score is generated automatically, and these short prompts do not verify Roman Hinglish, production voice rights or real-call performance. [Development evidence](evidence/tts_flash_delivery_v2.json) records 12 real WAVs, offline Chromium playback and successful pairing of fixture results, not human ratings.

## Measure process usage on Ubuntu

For a single test run on the target machine, stop the foreground preview above. With the same environment variables and compiled release binary, start a clean server and capture its PID. Run this before opening Studio or making other requests:

```sh
./target/release/swarai-api > ./flash-api.log 2>&1 &
api_pid=$!
# Wait until /health responds; then run with a new output folder.
curl --fail http://127.0.0.1:8787/health
python3 tools/smoke_flash_preview.py --linux-api-pid "$api_pid" --out ./flash-target-check
kill "$api_pid"
```

If the health request is early, retry it before starting the smoke test. Use the PID of the **same** server on the tested port, not the shell or another instance. If you set a different loopback port, pass it with `--port`. The optional Linux check confirms the measured process owns that loopback listener both before and after the run; a mismatched PID yields no success report. Run it as the same user as the Rust API. The 12 WAVs and timing report are unchanged. The optional `linux-footprint.json` adds the Rust API's and Python worker's separate peak resident memory and cumulative CPU seconds. Peaks are per-process lifetime, not simultaneous or combined RAM. The same report records the number of logical CPUs the Linux affinity mask allows for the API and Flash worker leaders. It does not publish CPU IDs or measure cgroup quotas, load, or available CPU time. Both counts matched the one- and two-CPU restrictions in the [development rehearsal](evidence/flash_linux_cpu_affinity.json), not on the factory machine. If a sampled allowed CPU count changes during the run, discard and rerun the measurement. CPU seconds are time spent on CPU, not elapsed download time. Worker CPU is reported since its start and after the first WAV. A restarted worker invalidates the report. No hostname, command line or environment is included. Share the reports with the CPU model, installed RAM and any thread-count override. On Windows, use the ordinary timing command; this optional check requires Linux `/proc`.

On Ubuntu, the [worker thread-count comparison](TTS_FLASH_THREADS_DEV_CPU.md) can measure local CPU and worker memory separately from the browser. The published development CPU results are not factory measurements and do not change the default. A [two-logical-CPU check](TTS_FLASH_TWO_LOGICAL_CPU.md) found two threads faster than four for warm complete WAVs under that restriction; keep the thread count fixed for repeatable clip hashes.

To disable the preview, stop SwarAI and restart it without `SWARAI_FLASH_PREVIEW_DIR`. No deployment, authentication or desktop installation is required.

### Recovery when an idle worker has stopped

The preview admits only one speech job at a time. An overlapping request
can return **Retry shortly** without altering the other tab's speech or
editing your draft. Retry after the running generation completes. See
the [three-tab development check](TTS_FLASH_TWO_LOGICAL_CPU.md#what-happens-when-three-requests-overlap).
This is not a concurrent-call feature.

The local API keeps the Flash worker between requests. If it has already
exited, the next Generate request now starts a fresh worker before sending
the script. It will take a cold start. If a worker stops during synthesis,
the request still fails and is not silently replayed. Generate again
explicitly after reviewing the error.

In a disposable Linux preview, stopping only the owned idle worker used to
give HTTP 502 on the next request; an explicit retry then returned HTTP 200.
After the change the first request after the idle exit returned HTTP 200
on the same Rust server process with a new Flash worker. The WAV was
byte-identical to the take before the exit. This does not establish Windows
process recovery, physical playback, or a production voice sign-off.

A separate [Chromium recovery check](evidence/flash_studio_mid_request_exit.json)
stopped the owned worker after it received a request, rather than while idle.
The browser received HTTP 502, labelled the retained WAV as the last successful
take, and sent no automatic retry. Pressing Generate again started a fresh
worker and returned the same WAV as the initial success. The three clicks
returned 200, 502 and 200 through the same loopback Rust server. This used
fault injection and real synthesis on Linux, not a native or production test.
