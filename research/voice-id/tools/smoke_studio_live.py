"""Exercise the actual loopback Rust Studio and configured Flash worker in Chromium."""

import argparse
import hashlib
import io
import os
import wave
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


SCRIPTS = (
    ("Try Hindi", "hindi_in", "hindi"),
    ("Try Indian English", "english_in", "indian-english"),
    ("Try Hinglish", "hinglish_in", "hinglish"),
)
PRESETS = (
    ("Ahana", "f1_female_natural"),
    ("Vaidehi", "f2_female_professional"),
    ("Anirban", "m1_male_natural"),
    ("Nakul", "m2_male_professional"),
)
CASES = tuple((*script, *voice) for script, voice in zip(SCRIPTS, (PRESETS[0], PRESETS[1], PRESETS[3]), strict=True))
ALL_CASES = tuple((*script, *voice) for script in SCRIPTS for voice in PRESETS)
FLASH_PATH = "/v1/audio/speech/flash-preview"


def check(port: int, width: int, all_voices: bool = False) -> None:
    cases = ALL_CASES if all_voices else CASES
    base = f"http://127.0.0.1:{port}"
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("SWARAI_CHROMIUM") or None)
        context = browser.new_context(viewport={"width": width, "height": 920},
                                      service_workers="block", accept_downloads=True)
        # Hash a clone of Chrome's actual fetch before Studio consumes the response.
        # This adds no extra HTTP request and does not change the response.
        context.add_init_script("""(() => {
          const fetchOriginal = window.fetch.bind(window);
          window.flashSmokeDigests = [];
          window.fetch = async (url, options) => {
            if (url === '/v1/audio/speech/flash-preview' && window.flashSmokeHoldNext) {
              window.flashSmokeHoldNext = false;
              window.flashSmokeStalled = JSON.parse(options.body);
              return new Promise((_, reject) => {
                options.signal?.addEventListener('abort', () => reject(options.signal.reason), {once: true});
              });
            }
            const response = await fetchOriginal(url, options);
            if (url === '/v1/audio/speech/flash-preview' && response.ok) {
              const data = await response.clone().arrayBuffer();
              const digest = await crypto.subtle.digest('SHA-256', data);
              const hash = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, '0')).join('');
              window.flashSmokeDigests.push({hash, bytes: data.byteLength});
            }
            return response;
          };
        })()""")
        page = context.new_page()
        requests, blocked, errors = [], [], []

        def local_only(route):
            parsed = urlsplit(route.request.url)
            if parsed.scheme == "http" and parsed.netloc == f"127.0.0.1:{port}":
                route.continue_()
            else:
                blocked.append(route.request.url)
                route.abort()

        context.route("**/*", local_only)
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("request", lambda request: requests.append(request.url))
        page.goto(base)
        expect(page.locator("#ttsAvailability")).to_contain_text("Local Flash preview · Not for production")
        expect(page.get_by_role("radio")).to_have_count(4)
        player, output = page.locator("#player"), page.locator("#output")
        generate = page.get_by_role("button", name="Generate speech", exact=True)
        download = page.get_by_role("link", name="Download WAV", exact=True)

        hashes_by_language: dict[str, set[str]] = {}
        for index, (button, mode, language, voice, slot) in enumerate(cases, start=1):
            page.get_by_role("button", name=button, exact=True).click()
            page.locator(f'input[name="ttsVoice"][value="{slot}"]').check()
            expect(output).to_be_hidden()
            script = page.locator("#ttsText").input_value()
            with page.expect_response(lambda response: response.url == base + FLASH_PATH
                                      and response.request.method == "POST", timeout=180_000) as receipt:
                generate.click()
            response = receipt.value
            assert response.ok, f"Flash returned HTTP {response.status} for {language}"
            assert response.request.post_data_json == {"text": script, "language": mode, "voice": slot}
            assert response.headers["content-type"].split(";")[0] == "audio/wav"
            expect(page.get_by_text("Audio ready.", exact=True)).to_be_visible()
            pace = page.locator("#previewPace")
            pace.select_option("1.08")
            if index == 1:
                # Native audio controls change the same browser property.
                player.evaluate("audio => { audio.playbackRate = 1.5; }")
                expect(pace).to_have_value("1.5")
                expect(pace.locator("option:checked")).to_have_text("1.50× (browser)")
                pace.select_option("1.08")
                expect(pace.locator("[data-browser-rate]")).to_have_count(0)
            assert player.evaluate("""async audio => {
                await audio.play();
                await new Promise(resolve => setTimeout(resolve, 200));
                const played = audio.currentTime > 0 && Math.abs(audio.playbackRate - 1.08) < 0.001;
                audio.pause();
                return played;
            }""")
            with page.expect_download() as saved:
                download.click()
            assert saved.value.suggested_filename == f"swarai-preview-{voice.lower()}-{language}.wav"
            original_download = saved.value.path().read_bytes()
            page.wait_for_function("n => window.flashSmokeDigests.length === n", arg=index)
            digest = hashlib.sha256(original_download).hexdigest()
            same_line_hashes = hashes_by_language.setdefault(language, set())
            assert digest not in same_line_hashes, f"{language}: {voice} returned the same WAV as another preset"
            same_line_hashes.add(digest)
            assert page.evaluate("n => window.flashSmokeDigests[n - 1]", index) == {
                "hash": digest, "bytes": len(original_download),
            }
            with wave.open(io.BytesIO(original_download), "rb") as wav:
                assert (wav.getnchannels(), wav.getsampwidth(), wav.getframerate()) == (1, 2, 24000)
                assert wav.getnframes() > 0
                pcm = wav.readframes(wav.getnframes())
                assert len(pcm) == wav.getnframes() * 2 and pcm != pcm[:2] * wav.getnframes()
            print(f"{width}px {language}: {voice}; nonconstant PCM delivered and downloaded unchanged; "
                  f"SHA-256 {digest}", flush=True)

        editor = page.locator("#ttsText")
        hint = page.locator("#flashInputHint")
        page.get_by_text("Engine information", exact=True).click()
        recheck = page.get_by_role("button", name="Check engine again")
        saved_url = download.get_attribute("href")
        saved_script = editor.input_value()

        def incomplete_status(route):
            status = route.fetch(max_retries=0)
            body = status.json()
            assert status.ok and body["tts_flash_preview_configured"]
            del body["tts_flash_preview_configured"]
            route.fulfill(response=status, json=body)

        health_url = base + "/health"
        page.route(health_url, incomplete_status)
        recheck.click()
        expect(page.locator("#details")).to_contain_text("engine status response was incomplete or inconsistent")
        expect(generate).to_be_disabled()
        expect(editor).to_have_value(saved_script)
        expect(download).to_have_attribute("href", saved_url)
        with page.expect_download() as kept:
            download.click()
        assert kept.value.path().read_bytes() == original_download
        page.unroute(health_url, incomplete_status)
        recheck.click()
        expect(generate).to_be_enabled()
        expect(download).to_have_attribute("href", saved_url)
        page.get_by_text("Engine information", exact=True).click()
        print(f"{width}px incomplete engine status preserved actual audio and draft; complete status restored generation.", flush=True)
        # Stall one repeat in the browser. Aborting this wait must not change
        # the draft or previous WAV, claim server cancellation, or replay it.
        stop_wait = page.get_by_role("button", name="Stop waiting", exact=True)
        expect(stop_wait).to_be_hidden()
        previous_url = download.get_attribute("href")
        previous_script = editor.input_value()
        page.evaluate("window.flashSmokeHoldNext = true")
        generate.click()
        expect(stop_wait).to_be_visible()
        expect(page.locator("#speak")).to_be_disabled()
        stop_wait.click()
        expect(page.locator("#ttsResult")).to_contain_text("The server may still finish this request.")
        expect(stop_wait).to_be_hidden()
        expect(generate).to_be_enabled()
        expect(editor).to_have_value(previous_script)
        expect(download).to_have_attribute("href", previous_url)
        expect(page.locator("#previousTake")).to_be_visible()
        attempted = page.evaluate("window.flashSmokeStalled")
        assert attempted["text"] == previous_script
        assert sum(urlsplit(url).path == FLASH_PATH for url in requests) == len(cases)
        with page.expect_response(lambda response: response.url == base + FLASH_PATH
                                  and response.request.method == "POST", timeout=180_000) as receipt:
            generate.click()
        assert receipt.value.ok and receipt.value.request.post_data_json == attempted
        expect(page.get_by_text("Audio ready.", exact=True)).to_be_visible()
        expect(page.locator("#previousTake")).to_be_hidden()
        with page.expect_download() as saved:
            download.click()
        assert saved.value.path().read_bytes() == original_download
        print(f"{width}px stopped waiting; script and previous take kept; one explicit retry returned identical WAV.", flush=True)

        for mode, text in (
            ("english_in", "Main power on mat kijiye."),
            ("hinglish_in", "Packing से पहले main power on mat kijiye।"),
            ("english_in", "Cash on delivery available nahi hai."),
            ("hinglish_in", "इस order में cash on delivery available nahin hai।"),
            ("english_in", "Parcel nahi bhejna."),
            ("hinglish_in", "अभी parcel nahin bhejna।"),
            ("english_in", "Parcel MAT BHEJNA."),
            ("hinglish_in", "अभी parcel mat bhejna।"),
            ("hinglish_in", "अभी parcel bhejna mat।"),
            ("hinglish_in", "रिपोर्ट आने तक dispatch nahi karna।"),
            ("hinglish_in", "रिपोर्ट आने तक dispatch karna mat।"),
            ("english_in", "Please dispatch NAHIN\u202FKARNA."),
        ):
            page.select_option("#ttsLang", mode)
            editor.fill(text)
            expect(output).to_be_hidden()
            expect(generate).to_be_disabled()
            expect(hint).to_contain_text("Flash can misread Roman Hindi")
            expect(editor).to_have_value(text)
            response = context.request.post(base + FLASH_PATH, data={
                "text": text, "language": mode, "voice": PRESETS[0][1],
            })
            assert response.status == 400
            assert response.json()["error"] == "flash_preview_roman_prohibition"
        page.select_option("#ttsLang", "hinglish_in")
        editor.fill("Packing से पहले main power on मत कीजिए।")
        expect(generate).to_be_enabled()
        editor.fill("इस order में cash on delivery available नहीं है।")
        expect(generate).to_be_enabled()
        for text in ("अभी parcel नहीं भेजना।", "अभी parcel मत भेजना।",
                     "अभी parcel भेजना मत।", "अभी parcel भेजना।",
                     "रिपोर्ट आने तक dispatch नहीं करना।", "रिपोर्ट आने तक dispatch करना मत।"):
            editor.fill(text)
            expect(generate).to_be_enabled()
            expect(editor).to_have_value(text)
        page.select_option("#ttsLang", "english_in")
        for text in ("Meet at 06:05.", "Arrive at 16:05, please."):
            editor.fill(text)
            expect(hint).to_contain_text("five minutes past four in the afternoon")
            expect(editor).to_have_value(text)
            expect(editor).not_to_have_attribute("aria-invalid", "true")
            expect(generate).to_be_enabled()
        for text in (
            "Use a ratio of 16:05.", "Pause at 16:05:59.", "Frame at 16:05.2.",
            "Meet at 16:15.", "Meet at five minutes past four in the afternoon.",
        ):
            editor.fill(text)
            expect(hint).to_be_hidden()
            expect(generate).to_be_enabled()
        for text, cue in (
            ("The stock code is O10.", "letter O as in orange"),
            ("Stock code: 010, please.", "digit zero"),
        ):
            editor.fill(text)
            expect(hint).to_contain_text(cue)
            expect(editor).to_have_value(text)
            expect(editor).not_to_have_attribute("aria-invalid", "true")
            expect(generate).to_be_enabled()
            with page.expect_response(lambda response: response.url == base + FLASH_PATH
                                      and response.request.method == "POST", timeout=180_000) as receipt:
                generate.click()
            assert receipt.value.ok
            assert receipt.value.request.post_data_json["text"] == text
            expect(page.get_by_text("Audio ready.", exact=True)).to_be_visible()
        editor.fill("Meet at 16:05. Stock code O10. Stock code is 010.")
        expect(hint).to_contain_text("minutes below ten")
        expect(hint).to_contain_text("letter O as in orange")
        expect(hint).to_contain_text("digit zero")
        for text in (
            "Room O10. Quantity 010.", "Stock code is 010.5.", "Stock code O10.5.",
            "Stock code 010-X.", "Stock code O10A.", "Stock code O100.",
            "The stock code starts with the letter O.", "Restock code O10.",
        ):
            editor.fill(text)
            expect(hint).to_be_hidden()
            expect(generate).to_be_enabled()
        for text in (
            "The sample bottle holds 50 L.", "Tank capacity is 50 L.",
            "The volume of 50 L was confirmed.",
        ):
            editor.fill(text)
            expect(hint).to_contain_text('“litre” or “litres”')
            expect(editor).to_have_value(text)
            expect(editor).not_to_have_attribute("aria-invalid", "true")
            expect(generate).to_be_enabled()
        for text in (
            "The sample bottle holds 50 mL.", "The sample bottle holds 50 litres.",
            "The pipe is model 50 L.", "Tank capacity is 50 LX.",
            "The sample bottle holds 50.5 L.", "The sample bottle holds 50-L part.",
            "Restock holds-50 L.",
        ):
            editor.fill(text)
            expect(hint).to_be_hidden()
            expect(generate).to_be_enabled()
        for text in ("The sample bottle holds 50 L.", "The sample bottle holds fifty litres."):
            editor.fill(text)
            with page.expect_response(lambda response: response.url == base + FLASH_PATH
                                      and response.request.method == "POST", timeout=180_000) as receipt:
                generate.click()
            assert receipt.value.ok
            assert receipt.value.request.post_data_json["text"] == text
            expect(page.get_by_text("Audio ready.", exact=True)).to_be_visible()
            assert page.evaluate("document.documentElement.scrollWidth === innerWidth")
        page.select_option("#ttsLang", "hindi_in")
        editor.fill("तकनीशियन आज 16:05 पर आएगा।")
        expect(hint).to_be_hidden()
        expect(generate).to_be_enabled()
        page.select_option("#ttsLang", "hinglish_in")
        editor.fill("Pickup आज at 16:05 होगा। Stock code O10 है। Sample bottle holds 50 L।")
        expect(hint).to_be_hidden()
        expect(generate).to_be_enabled()
        for mode, text in (
            ("hinglish_in", "Plate का size 2*3 inches है।"),
            ("english_in", "The plate is 2 × 3 inches."),
        ):
            page.select_option("#ttsLang", mode)
            editor.fill(text)
            expect(hint).to_contain_text("name the length and width")
            expect(editor).to_have_value(text)
            expect(generate).to_be_enabled()
        editor.fill("The plate is two inches long and three inches wide.")
        expect(hint).to_be_hidden()
        page.select_option("#ttsLang", "hinglish_in")
        rating = "इस label पर 24 V DC लिखा है।"
        editor.fill(rating)
        expect(hint).to_contain_text("number and unit as English words")
        expect(editor).to_have_value(rating)
        expect(generate).to_be_enabled()
        for text in ("इस label पर twenty-four volts DC लिखा है।", "इस shop में AC लिखा है।"):
            editor.fill(text)
            expect(hint).to_be_hidden()
        page.select_option("#ttsLang", "english_in")
        editor.fill("The label says 24 V DC.")
        expect(hint).to_be_hidden()
        page.select_option("#ttsLang", "hinglish_in")
        # Advice is limited to compact Hinglish tolerances. Keep the script
        # editable and send the original symbol when Generate is requested.
        compact = "इस fixture की tolerance ±2 millimeters है।"
        editor.fill(compact)
        expect(hint).to_contain_text("कम या ज़्यादा")
        expect(editor).to_have_value(compact)
        expect(editor).not_to_have_attribute("aria-invalid", "true")
        expect(generate).to_be_enabled()
        with page.expect_response(lambda response: response.url == base + FLASH_PATH
                                  and response.request.method == "POST", timeout=180_000) as receipt:
            generate.click()
        assert receipt.value.ok and receipt.value.request.post_data_json["text"] == compact
        expect(page.get_by_text("Audio ready.", exact=True)).to_be_visible()
        for text in ("इस fixture की tolerance दो millimeters कम या ज़्यादा है।", "इस manual में ± चिह्न है।"):
            editor.fill(text)
            expect(hint).to_be_hidden()
            expect(generate).to_be_enabled()
        page.select_option("#ttsLang", "english_in")
        editor.fill("The permitted variation is ±2 millimeters.")
        expect(hint).to_be_hidden()
        expect(generate).to_be_enabled()
        page.select_option("#ttsLang", "hinglish_in")
        editor.fill("Please dispatch se pehle battery backup check kar lijiye.")
        expect(output).to_be_hidden()
        expect(generate).to_be_disabled()
        expect(hint).to_contain_text("Use both scripts for Hinglish")
        assert sum(urlsplit(url).path == FLASH_PATH for url in requests) == len(cases) + 6
        assert not any(urlsplit(url).path == "/v1/audio/speech" for url in requests)
        assert not blocked and not errors, (blocked, errors)
        context.close()
        browser.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--width", type=int, choices=(320, 390, 1440), default=390)
    parser.add_argument("--all-voices", action="store_true", help="play and download all 12 preset/language pairs")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if not __debug__:
        parser.error("Run without optimization so audio checks remain active")
    check(args.port, args.width, args.all_voices)


if __name__ == "__main__":
    main()
