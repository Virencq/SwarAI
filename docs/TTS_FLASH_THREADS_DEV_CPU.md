# Flash preview: CPU thread-count comparison

This is a **Milestone 1 viability check** for the pinned Flash candidate, not factory acceptance or production tuning. It does not change defaults. The target i5 has not been measured.

The Linux tool launches a fresh worker for each setting in three balanced orders: 1/2/4, 4/1/2, then 2/4/1. It measures worker initialization and the first WAV separately, then runs the same four mixed-script prompts (one per candidate voice), serially, at each setting. Samples measure synthesis plus writing a complete, validated WAV, not time to first playable audio or HTTP latency. Linux `VmHWM` is the worker process's peak resident memory; it does not include Rust, the browser or other services. Shared/cloud CPU contention can affect timing.

## Repeat on Ubuntu

After installing the [pinned local Flash assets and dependencies](FLASH_LOCAL_PREVIEW.md), run from the repository root:

```sh
.venv-flash/bin/python tools/benchmark_flash_threads.py \
  --assets .flash-assets --out flash-threads-local
```

Use an unused output directory. Keep the host otherwise idle; the tool starts one CPU worker at a time, with no service or network model acquisition. The report contains 9 load timings and first WAVs, 36 subsequent samples with audio durations and hashes, and 9 worker peak RSS readings.

## Development CPU result

Linux, AMD EPYC 9V74, CPU Torch 2.8.0, Python 3.12.16. Twelve warm WAVs per thread count; first timings exclude worker initialization.

| Threads | Worker init p50 | First WAV p50 after init | Warm WAV p50 | Warm median RTF | Peak worker RSS across trials |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 4.36 s | 3.01 s | 3.90 s | 1.07 | 1153.8–1188 MiB |
| 2 | 4.18 s | 2.22 s | 2.51 s | 0.70 | 1164.2–1198.3 MiB |
| 4 | 4.24 s | 2.00 s | 1.82 s | 0.49 | 1166.6–1190.9 MiB |

Four threads cut median warm file-generation time by about 27% relative to two here; one thread was slower than real time on the median. Worker memory was broadly similar. All 45 file digests were checked. Each fixed thread setting produced byte-identical WAVs across three workers. Across settings hashes were not universally identical; the first trial had the same sample counts, and PCM differences compared with two threads were at most one level in signed 16-bit samples. This is not a listening verdict.

Keep the two-thread default until a native i5 run shows whether four threads help without starving other processes. This work does not verify production quality, Roman-only Hinglish, one-to-three-call concurrency or total system RAM. [Per-trial timings and waveform checks](evidence/tts_flash_threads_dev_cpu.json).
