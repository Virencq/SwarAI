# Flash on two logical CPUs: keep the two-thread default

This was a development-VM capacity check for the production TTS decision, not the target Intel benchmark. The [unrestricted worker-only comparison](TTS_FLASH_THREADS_DEV_CPU.md) ran faster with four threads. That result did not establish that four would help when fewer CPU slots are available.

Build the release Rust API and follow the [Ubuntu measurement guide](FLASH_LOCAL_PREVIEW.md#measure-process-usage-on-ubuntu). For each trial start the server with Linux `taskset -c 1,2` (or choose two allowed logical CPUs) and change `SWARAI_TTS_THREADS` between fresh starts. This run on an AMD EPYC 9V74 development VM used 2, 4, 4 and 2 worker threads in that order. The worker inherits the API's CPU affinity. Each trial used the same [delivery-v2](FLASH_LOCAL_PREVIEW.md#follow-up-delivery-check) set via `--corpus delivery-v2` and the real loopback Flash preview. Each timed request includes the full WAV transfer, and the first includes model startup. Memory peaks are per process, not a combined peak.

| Trial | Worker threads | First complete WAV | Median next 11 | API peak RSS | Worker peak RSS |
|---|---:|---:|---:|---:|---:|
| 1 | 2 | 7.994 s | 2.455 s | 3732 KiB | 1189556 KiB |
| 2 | 4 | 7.752 s | 2.634 s | 3856 KiB | 1204056 KiB |
| 3 | 4 | 7.845 s | 2.714 s | 3696 KiB | 1203720 KiB |
| 4 | 2 | 7.659 s | 2.385 s | 3788 KiB | 1201560 KiB |

On this restricted host, two threads had the lower warm median in both runs. Four was not consistently better at first-request time either. All 48 WAVs passed structural checks. Repeat WAVs at the same thread count were byte-identical. Across thread counts, 9 of 12 were byte-identical; the other three had identical lengths and at most 54 PCM16 samples changed, each by one integer unit. This is consistent with tiny numerical differences, not proof of perceptual equivalence. Keep thread count fixed for exact hash-based listening comparisons. Both the preview-only health and negative endpoint checks passed. See the [raw counters and hashes](evidence/tts_flash_two_logical_cpu.json).

Keep the two-thread default until native measurements justify a change. An affinity-limited, shared EPYC VM is not the factory Intel host. These runs do not measure first playable audio, production calls, listening acceptance, Windows behavior or voice clearance. No runtime or production configuration changed.
