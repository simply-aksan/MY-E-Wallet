# AI-Native Prompt Pack — Execution Guide

Folder ini berisi 7 prompt eksekusi terstruktur bergaya *AI-native* untuk membangun ekosistem **Aurelia Pay** secara bertahap, terverifikasi, dan terus diaudit.

## Cara Menggunakan Prompt Pack Ini

1. **Jalankan ketat 1 fase per sesi/iterasi** (Antigravity, Claude Code, atau Codex). Jangan gabungkan dua fase sekaligus agar konteks tetap tajam dan audit tidak longgar.
2. **Cara memanggil builder agent:**
   ```text
   Baca AGENTS.md dan eksekusi penuh instruksi di docs/prompts/phase-01.md.
   Patuhi seluruh INV-01..INV-12, jalankan seluruh verification commands,
   dan laporkan hasil Phase Self-Audit Checklist dengan bukti nyata sebelum berhenti.
   ```
3. **Aturan Gate Antar-Fase:** Jangan pernah lanjut ke Fase `N+1` bila ada 1 pun test, lint, trigger DB, atau security check pada Fase `N` yang gagal atau di-skip.
4. **Continuous Audit Loop (Sangat Disarankan):** Setelah builder agent selesai di Fase `N`, jalankan sesi audit independen (*read-only reviewer*) menggunakan prompt:
   ```text
   Audit hasil implementasi Fase N terhadap AGENTS.md, docs/db-schema/02-database-schema.md,
   dan docs/security/03-security-and-audit-spec.md. Cari celah concurrency, bypass keamanan,
   .unwrap(), query tanpa transaksi, atau constraint yang dilonggarkan. Laporkan temuan kritis.
   ```

## Urutan Fase

| Fase | File | Fokus Utama |
| :--- | :--- | :--- |
| **Fase 1** | `phase-01.md` | Cargo Workspace, 7 Migrasi SQLx (27 tabel + triggers + 64 sharded system wallets), Docker Compose Full-Stack, CI Security Gate |
| **Fase 2** | `phase-02.md` | Identity, Hybrid Auth (Email+Phone OTP), Argon2id+Pepper+Semaphore, PASETO v4 + Redis Revocation, Biometric Signing, Lua Rate Limit, Hash-Chained Audit |
| **Fase 3** | `phase-03.md` | Core Double-Entry Ledger, Two-Phase Hold Engine, Scoped Idempotency, Outbox, Deposit/Withdraw via Built-in `mock-gateway` + HMAC Webhooks |
| **Fase 4** | `phase-04.md` | Pockets, QR Pay, Split Bill, Scheduled Transfers, Virtual Card Auth-Capture, Rule-Based Fraud/Velocity Engine |
| **Fase 5** | `phase-05.md` | Rust Worker (Outbox SSE/Push, Scheduler, Sweeper, Reconciliation), MinIO AES-GCM e-KYC Vault, Cashflow Analytics, Admin RBAC & Maker-Checker |
| **Fase 6** | `phase-06.md` | Adversarial Hardening: `proptest`, Concurrency/Chaos Tests, OWASP API Top 10 Suite, `k6` Load Benchmarks, Distroless Production Dockerfiles |
| **Fase 7** | `phase-07.md` | Aesthetic Clients: OpenAPI Codegen + Flutter Mobile App (*Obsidian & Champagne*) + Next.js Admin Backoffice (*Editorial Light*) |
