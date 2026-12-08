# Architecture Decision Records

## ADR-001: Rust owns the production runtime

**Status:** Accepted

The API, session orchestration, audio streaming, model lifecycle, configuration and observability are implemented in Rust. Model inference may use a compatible native backend or a clearly isolated adapter where necessary.

**Reason:** predictable resource management, cross-platform native deployment, concurrency and a single production language.

## ADR-002: Model-independent interfaces

**Status:** Accepted

TTS, STT, language detection and optional speaker embedding are exposed through stable internal traits. A model is a replaceable adapter, not the product architecture.

**Reason:** model quality, licensing, language coverage and hardware requirements change over time.

## ADR-003: CPU-first and lazy loading

**Status:** Accepted

CPU-only operation is the baseline. GPU acceleration is optional. Models load on demand and can be unloaded under memory pressure.

**Reason:** the product must run on modest Windows/Linux/macOS systems and should not reserve large amounts of RAM or VRAM while idle.

## ADR-004: India-first language scope

**Status:** Accepted

The first quality gates are Hindi, Indian English and natural Hinglish code-switching, with automatic language routing.

**Reason:** benchmark quality on the intended market before expanding language count.

## ADR-005: No mandatory Docker or WSL

**Status:** Accepted

The standard developer and deployment path uses native Rust tooling and platform installers. Containers may be documented as optional deployment choices later.

**Reason:** straightforward Windows development and simpler end-user installation.

## ADR-006: No unverified model winner

**Status:** Accepted

Candidate models remain experimental until their exact model card, weights licence, commercial rights, language quality, memory use and latency are checked.

**Reason:** a tiny model is not automatically natural, multilingual or commercially usable.
