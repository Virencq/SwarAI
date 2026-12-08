# Architecture Decision Records

## ADR-001: Rust owns the production runtime

**Status:** Accepted

The API, session orchestration, audio streaming, model lifecycle, configuration and observability are implemented in Rust. Model inference may use a compatible native backend or a clearly isolated adapter where a model cannot yet run reliably in Rust.

## ADR-002: Model-independent interfaces

**Status:** Accepted

TTS, STT, language detection and optional speaker embedding are exposed through stable internal traits. A model is a replaceable adapter, not the product architecture.

## ADR-003: CPU-first and lazy loading

**Status:** Accepted

CPU-only operation is the baseline. GPU acceleration is optional. Models load on demand and can be unloaded under memory pressure.

## ADR-004: India-first language scope

**Status:** Accepted

The first quality gates are Hindi, Indian English and natural Hinglish code-switching, with automatic language routing.

## ADR-005: No mandatory Docker or WSL

**Status:** Accepted

The standard developer and deployment path uses native Rust tooling and platform installers. Containers may be documented as optional deployment choices later.

## ADR-006: No unverified model winner

**Status:** Accepted

Candidate models remain experimental until their exact model card, weights licence, commercial rights, language quality, memory use and latency are checked.

## ADR-007: Mithi Tiny is the first experimental TTS adapter

**Status:** Accepted for MVP evaluation; not production approval.

Mithi Tiny is integrated through a Rust-managed local process boundary. Its model card declares Apache-2.0 and commercial use with attribution, and documents CPU support and Hindi/English coverage. The model has limited voices, flatter prosody, no published MOS and no native Hinglish mode. Python dependencies remain isolated from the API process.

The Hindi Piper Pratham model is not selected for paid use because its voice model card identifies a CC BY-NC-SA 4.0 training dataset. Supertonic 3 remains an alternative requiring OpenRAIL-M downstream compliance review.
