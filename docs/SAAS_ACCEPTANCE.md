# SwarAI commercial SaaS acceptance gates

Status: approved architecture; implementation and verification pending unless evidenced separately.

## Products
- Engine: inference, streaming, orchestration and versioned APIs.
- Studio: registration, login, organization workspace, TTS/STT, voice library, consent-based cloning, history, developer documentation, API keys, usage, webhooks, subscription and settings.
- Admin: separate privileged interface for customers, plans, entitlements, billing, model management, capacity, audit, branding and account suspension.

## P0 security
Fail closed on unauthenticated remote access. Implement persistent accounts, Argon2id password hashes, secure sessions, CSRF protection, registration verification, password recovery, scoped hashed API keys, revocation, rate limits, tenant authorization and audit. No default production credentials. Separate admin authorization from customer roles. Test cross-tenant denial and key revocation.

## P5 developer platform
Versioned authenticated speech and realtime APIs, key lifecycle UI, OpenAPI and streaming contracts, usage attribution, quota enforcement, signed webhooks, AgentsOS integration. Keep business agent workflows in AgentsOS.

## P6 commercial
Persistent organization and subscription records, configurable plans, entitlements, usage ledger, payment provider integration with verified idempotent webhooks, customer and admin dashboards, white-label settings. Never present simulated billing or usage as live data.

## P7 release
Native Linux installer, TLS reverse proxy, backups, migrations, recovery, security acceptance, CPU/RAM and voice quality benchmarks. No mandatory Docker or paid external speech APIs. Preserve Windows development support. No GitHub Actions until authorized.

## Deployment constraints
Single lightweight Rust backend initially; separate logical interfaces and authorization boundaries. SQLite is a candidate for single-node deployment, subject to concurrency and migration tests. Target i5-7500U / 12 GB / 1–3 calls. Public release blocked until security and functional acceptance passes.
