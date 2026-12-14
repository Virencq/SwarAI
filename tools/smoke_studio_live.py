"""Exercise the actual loopback Rust Studio and configured Flash worker in Chromium."""

import argparse
import hashlib
import io
import os
import wave
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


CASES = (
    ("Try Hindi", "hindi_in", "hindi", "Ahana", "f1_female_natural"),
    ("Try Indian English", "english_in", "indian-english", "Vaidehi", "f2_female_professional"),
    ("Try Hinglish", "hinglish_in", "hinglish", "Nakul", "m2_male_professional"),
)
FLASH_PATH = "/v1/audio/speech/flash-preview"


def check(port: int, width: int) -> None:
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

        for index, (button, mode, language, voice, slot) in enumerate(CASES, start=1):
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
            page.locator("#previewPace").select_option("1.08")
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

        page.locator("#ttsText").fill("Please dispatch se pehle battery backup check kar lijiye.")
        expect(output).to_be_hidden()
        expect(generate).to_be_disabled()
        expect(page.locator("#flashInputHint")).to_contain_text("Use both scripts for Hinglish")
        assert sum(urlsplit(url).path == FLASH_PATH for url in requests) == len(CASES)
        assert not any(urlsplit(url).path == "/v1/audio/speech" for url in requests)
        assert not blocked and not errors, (blocked, errors)
        context.close()
        browser.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--width", type=int, choices=(390, 1440), default=390)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    if not __debug__:
        parser.error("Run without optimization so audio checks remain active")
    check(args.port, args.width)


if __name__ == "__main__":
    main()
