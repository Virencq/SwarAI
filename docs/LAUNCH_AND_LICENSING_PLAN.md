# SwarAI Launch, Open-Core Licensing & Sellable Demo Plan

**Date:** 2026-12-27  
**Namespace:** `Virencq/SwarAI` (*SwarAI — Voice Intelligence Engine*)  
**Goal:** Turn SwarAI from a strong private Rust engine into a credible, legally clean, sellable India-first voice platform — without stalling revenue from `wacrm` + `AgentsOS`.

---

## 1. Open-Core Licensing Strategy

SwarAI currently has **no `LICENSE` file** in the repository. Choose a license boundary *before* making any part public.

### Recommended Split: Apache-2.0 Core + Commercial Layer

| Layer | License | What Lives Here | Why |
| :--- | :--- | :--- | :--- |
| **Core Runtime & API** | `Apache-2.0` (with `NOTICE`) | `swarai-core`, `swarai-models`, single-node `swarai-api`, REST/WebSocket surface, pure-Rust DSP/μ-law codec, single-user Studio UI, `runtime/` worker protocol | Maximizes developer trust, stars, and Rust ecosystem adoption; gives enterprise legal teams an unambiguous patent grant. |
| **Commercial / Cloud / Enterprise** | Proprietary (separate private repo or `ee/` dir excluded from Apache-2.0) | Multi-tenant PostgreSQL store, billing/INR metering, per-tenant quotas & rate limits, managed voice packs, SSO/RBAC/audit export, SLA monitoring, SIP/VoiceLink/WhatsApp-call orchestration, commercial fine-tuned Indian voices | Protects your revenue moat so cloud providers/agencies cannot resell your hosted SaaS for free. |
| **Model Weights & Datasets** | Separate per-model terms (`docs/MODEL_LICENSE_REGISTER.md`) | External downloads only — never bundle weights directly in the Git repo | A permissive code license never overrides dataset/weight restrictions. |

### Alternative (if you want stronger fork protection)
- Use **AGPL-3.0** (or **Elastic License 2.0 / BSL 1.1** converting to Apache-2.0 after 3–4 years) for `swarai-api`, while keeping `swarai-core` and SDKs `MIT`/`Apache-2.0`.
- **Avoid** calling BSL/ELv2 "open source" in launch posts — developers on Hacker News/Reddit punish inaccurate labeling. Say *"source-available"* if you choose BSL/ELv2, or stick cleanly to **Apache-2.0 core + proprietary SaaS**.

### Hard Model-License Guardrails (Do Not Violate in Paid Tiers)
- **Allowed (pending full dependency audit):**
  - `Oomni/mithi-tiny` — declared `Apache-2.0` (commercial use with attribution).
  - `ggml-org/whisper.cpp` + OpenAI Whisper multilingual weights — `MIT`.
  - Check **AI4Bharat Indic-Parler-TTS** (verify exact Hugging Face model card revision and dataset provenance before commercial bundling) or other `Apache-2.0`/`MIT` Indian TTS models as the expressive demo tier.
- **Excluded / Caution:**
  - **Piper `hi_IN` Pratham** — CC BY-NC-SA 4.0 training dataset (non-commercial).
  - **Coqui XTTS-v2** — CPML non-commercial license (do **not** use for paid SaaS or paid client demos without a commercial license).
  - **Supertone Supertonic 3** — OpenRAIL-M (use restrictions & downstream pass-through obligations; requires separate review).
- **Legal checklist before public commercial launch:**
  - Add root `LICENSE` (Apache-2.0) + `NOTICE` + contributor agreement (`DCO` or `CLA` if accepting PRs into a repo you plan to dual-license).
  - Complete India trademark/domain search for **"SwarAI Voice Intelligence Engine"** (note in `docs/PRODUCT_IDENTITY.md` flags unrelated projects using "SwarAI").
  - Disclose AI-generated speech and enforce speaker consent logs (already modeled with SHA-256 provenance and revocation in `store.rs`) per telecom/privacy regulations.

---

## 2. Deep Audit: Cloning & Voice Quality Pipeline

Findings verified directly against the current codebase (commit `d21e8e0`):

### Critical Gaps Blocking a Sellable Audio Demo

| Priority | Location | Issue Found | Impact on Buyers / Audio Quality | Fix |
| :--- | :--- | :--- | :--- | :--- |
| **P0** | `runtime/clone_worker.py` | No concrete `clone_engine.py` implementation ships — only the worker contract + unit-test stub. | Neural cloning cannot run out of the box yet; `cloning_backend` falls back to `"dsp_profile"`. | Implement one real `clone_engine.py` adapter against a commercially cleared expressive Hindi/English model (GPU-first for demos, CPU fallback where viable). |
| **P0** | `crates/swarai-core/src/audio.rs:200-220` | `apply_pitch_and_speed()` uses naive playback-rate linear resampling (`factor = speed * 2^(pitch/12)`). | Raising pitch speeds speech up ("chipmunk"); lowering pitch slows it down. **`kavi_deep` (`-2.0` semitones in `swarai-models/src/lib.rs:735-741`) slows audio by ~10.9% and shifts formants unnaturally.** | Stop faking voice personas via pitch-resampling; use real speaker embeddings/style prompts or a proper pitch-preserving time-scaler (WSOLA/phase vocoder) only as a post-processing knob. |
| **P0** | `crates/swarai-core/src/audio.rs:173-194, 300-307` | `resample_linear()` downsamples 24 kHz → 8 kHz G.711 μ-law telephony with **no anti-aliasing low-pass filter**. | High-frequency Hindi sibilants (`स`, `श`, `च`, `छ`) fold back below 4 kHz, causing harsh metallic artifacts on phone calls. | Add a lightweight low-pass filter (e.g., 4th-order Butterworth/biquad cascade or windowed-sinc FIR at ~3.4–3.6 kHz) before downsampling to 8 kHz. |
| **P1** | `crates/swarai-api/src/handlers.rs:840-850` | Cloned voice path (`clone_engine.synthesize_cloned`) **bypasses `code_switch_hinglish` span routing**. | Mixed Hindi/English text sent to a cloned voice doesn't benefit from language span splitting. | Pass `code_switch_hinglish` through when using bilingual-non-native clone backends (or use a natively Hinglish-capable model). |
| **P1** | `runtime/clone_worker.py:76-83` | `reference_wav` path is re-sent and re-processed on every synthesis call; no embedding cache; `torch.set_num_threads(threads)` is never called; no duration/SNR/silence validation on uploaded samples. | Slow TTFA (models re-encode speaker prompts on every turn), noisy uploads produce broken clones, thread over-subscription on CPU hosts. | Cache speaker conditioning embeddings in memory keyed by `(voice_id, sample_sha256)`; validate reference WAV (e.g., 3–30s, non-silent RMS, no heavy clipping); set thread count inside the engine init. |
| **P1** | `crates/swarai-models/src/clone.rs:22-28` | `stability`, `similarity_boost`, and `style` are accepted/stored by the API but **never sent** to `clone_worker.py`. | Studio sliders appear non-functional for cloned voices. | Forward validated control params in `CloneRequest` (and document clearly which params the active engine honors). |
| **P1** | `crates/swarai-core/src/text.rs:238-298` | `split_code_switched_spans()` only splits on **script** (Devanagari vs ASCII). | Romanized Hinglish (`"Aapka order confirm ho gaya hai"`) stays tagged `"en"` and is spoken with an English accent. | Re-use `HINGLISH_MARKERS` at word/phrase level for Romanized Hindi spans, or add a compact transliteration step before synthesis when the model expects Devanagari. |
| **P2** | `crates/swarai-core/src/audio.rs:243-269` | `concat_pcm_with_pause()` applies a fixed 30 ms gap and 4 ms fade with **no RMS loudness normalization** across stitched spans. | Noticeable volume jumps when switching between Devanagari (`hi`) and English (`en`) segments in one sentence. | Normalize each span to a consistent target RMS (with soft limiter) before stitching. |
| **P2** | `crates/swarai-api/src/handlers.rs:825, 845-850` | Clone requests acquire the **same `tts_permit` semaphore** as Mithi Tiny even though they run in separate worker processes. | A slow clone request blocks fast Mithi Tiny requests unnecessarily. | Add a separate bounded concurrency permit for clone workers (default `1`). |

---

## 3. Fastest Path to a Sellable Demo (Not a Toy Demo)

Buyers decide whether to trust a voice AI product in **5 seconds of audio**. Do **not** demo flat Mithi Tiny output on a laptop CPU and expect ElevenLabs-level reactions.

### Two-Tier Demo Architecture
1. **Tier A — Fast Edge / CPU Mode (`Mithi Tiny`, already wired):** Position honestly as ultra-low-cost, offline, deterministic CPU fallback for numbers, OTPs, IVR menus, and factory alerts.
2. **Tier B — Expressive Demo / Production Mode (GPU worker behind `clone_engine.py`):** Rent a cheap single GPU instance (or run locally on a 20/30/40-series card) purely for natural Hindi/Indian-English/Hinglish voice demos and paying pilots. Keep the Rust API, caching, μ-law telephony output, consent store, and Studio UI identical.

### 14-Day Execution Sprint

| Days | Deliverable | Success Criterion |
| :--- | :--- | :--- |
| **1–2** | Audio polish in `swarai-core` | Add anti-aliasing low-pass filter before 8 kHz μ-law output; add per-span RMS normalization in `concat_pcm_with_pause()`; stop advertising pitch-slowed `kavi_deep` as a separate natural voice. |
| **3–6** | First real `clone_engine.py` + reference checks | Wire one commercially cleared expressive Hindi/English model behind `SWARAI_CLONE_DIR` with speaker-embedding caching (keyed by SHA-256), ref-WAV duration/RMS checks, and benchmark numbers from `tools/benchmark_tts.py`. |
| **7–9** | Real telephony audio test | Record 10 real Indian B2B phrases (Devanagari, Indian English, Romanized Hinglish, ₹ amounts, dates, hospital/factory names) played back in **8 kHz μ-law** (what callers actually hear) and save side-by-side clips. |
| **10–12** | One killer end-to-end integration | Wire SwarAI as the voice endpoint for **one** real workflow — either **WACRM / AgentsOS** (Hindi sales follow-up call) or **Orbito** (voice-enabled desktop AI workspace). |
| **13–14** | Public demo + 5 pilot pitches | Publish a 45-second video/audio demo page (no login required), real latency/RAM benchmark table, and pitch 5 Indian SMB/call-center/factory contacts for a paid pilot. |

---

## 4. Launch & Positioning Playbook

### Narrative That Stands Out
Don't pitch *"another ElevenLabs clone."* Pitch the **exact wedge nobody owns yet**:
> **"Self-hostable, consent-first voice intelligence built in Rust for Hindi, Indian English & Hinglish — engineered for Indian telephony (8 kHz μ-law), low latency, and predictable INR costs."**

### Cross-Repo Brand Flywheel (Virencq Ecosystem)
- **`Orbito` (recognition driver):** Ship `v0.2.0` (smaller installer after removing bundled voice crates) + update README with the real release link + post a 40s workflow demo showing Orbito calling SwarAI for voice.
- **`wacrm` + `AgentsOS` (immediate livelihood):** Keep selling the Indian B2B Sales Control System (WhatsApp + Company Protection + dialer + ERPNext quotes) right now; drop SwarAI in once Tier B audio beats your current vendor on real Hinglish phone calls.
- **`SwarAI` (long-term technical moat + SaaS):** Open-source the Apache-2.0 engine with real benchmark audio once P0 fixes + `clone_engine.py` pass evaluation.

### Simple Pricing Hypothesis to Test (Indian Market)
- **Pilot / Setup:** One-time integration fee (₹15,000–₹40,000) to connect telephony/WhatsApp/CRM + custom pronunciation dictionary + voice profile.
- **Hosted API (Starter / Growth):** Predictable INR monthly bundles (e.g., per minute or per 100k chars, priced clearly below USD ElevenLabs bills for Indian SMBs).
- **Self-Hosted Enterprise License:** Annual license per server/node for hospitals, factories, and finance teams that refuse cloud audio storage.
