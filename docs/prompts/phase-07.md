# PHASE 07 — Aesthetic Frontend Ecosystem: Flutter Mobile App (Obsidian & Champagne) & Next.js Admin Backoffice (Editorial Light)

[READ_FIRST]
- AGENTS.md
- docs/design/04-aesthetic-design-system.md (FOLLOW EVERY TOKEN & ANTI-SLOP RULE STRICTLY)
- docs/api/05-api-and-event-contracts.md
- backend/openapi.json

[OBJECTIVE]
Build BOTH high-craft client applications wired directly to the verified Rust backend via OpenAPI codegen:
1. `mobile/` — **Aurelia Pay Flutter App (iOS & Android)** with *Obsidian & Champagne Fintech* luxury aesthetics, 120fps Impeller motion, hardware biometric signing, SSE real-time balance animation, and full feature coverage.
2. `admin-web/` — **Aurelia Ops Next.js Backoffice** with *Editorial Light FinOps* aesthetics for Ledger Reconciliation, Maker-Checker Approvals, encrypted e-KYC Review, Risk Cases, and Audit Chain inspection.

[DELIVERABLES]
### Part A — Flutter Mobile App (`mobile/`)
1. **Design System Foundation FIRST (`mobile/lib/theme/`):**
   - `AureliaColors` (`ThemeExtension`) with exact tokens from `04-aesthetic-design-system.md` (`#090A0D` canvas, `#12141A` surface1, `#1A1D26` surface2, `#14FFFFFF` hairline borders, `#D8BC88` champagne accent, `#22C58B` inflow, `#EAB354` hold, `#E55353` danger).
   - Typography system (`Plus Jakarta Sans` + `Inter` + `JetBrains Mono`) with a reusable `MoneyText` widget enforcing `FontFeature.tabularFigures()` everywhere.
   - Custom reusable components: `ObsidianCard` (hairline border), `RollingBalanceCounter` (odometer animation + haptic), `ObsidianSkeleton` (shimmer loading), `TactilePinPad` (custom 6-digit pad with shake animation), `PrivacyBlurToggle`.
2. **Type-Safe API, Auth & Realtime Layer (`mobile/lib/core/`):**
   - Generated Dart OpenAPI client from `backend/openapi.json` + `dio` interceptors injecting `X-Device-Id`, `X-App-Version`, `X-Platform`, `Idempotency-Key` (auto-UUID per financial action), and automatic silent refresh-token rotation stored strictly in `flutter_secure_storage`.
   - Hardware Biometric Service (`local_auth` + platform keystore asymmetric signing — NEVER storing user PIN on device!).
   - SSE Client connecting to `/api/v1/events/stream` feeding Riverpod providers so balance & transaction list update instantaneously with smooth animation.
3. **Complete Mobile Screens (Pixel-Perfect & Aesthetic):**
   - **Onboarding & Auth:** Splash, Register (Hybrid Email+Phone+Handle), OTP Verification, Login, PIN Setup & Biometric Enrollment.
   - **Home Dashboard:** Hero Balance Card (`RollingBalanceCounter` + Available vs Held pill + Privacy Blur), Quick Actions (Top-Up, Transfer, QR Scan, Withdraw), Horizontal **Pockets Carousel** (progress bars + lock badge), Recent Transactions with crisp category icons & infinite keyset scroll.
   - **Transfer & Inquiry Flow:** Input `@handle` / account number -> Recipient Inquiry card (`masked_name` + avatar) -> Amount pad + Fee transparency -> Biometric / Tactile PIN sheet -> Animated Success + **Boutique Digital Receipt** (share/copy `TRX-...`).
   - **Pockets Management:** Create/edit pocket, lock toggle, instant Available <-> Pocket move.
   - **QR Pay & Split Bill:** Static/Dynamic QR generator & scanner/resolver + Split Bill creator & participant status tracker with partial payment progress bar.
   - **Scheduled Transfers:** Create recurring/one-time schedule, pause/resume/cancel, run history.
   - **Virtual Card Studio:** Interactive **3D-Tilt Metallic Obsidian Card** (gyroscope/pointer specular shimmer), Freeze instant desaturation animation, Spending Controls sliders, Biometric-gated 30s ephemeral PAN/CVV Reveal.
   - **Cashflow Analytics:** Interactive spline chart (`7d | 30d | 90d`) with scrub haptic tooltip + category breakdown.
   - **Security & e-KYC Center:** Upload KTP/Selfie for tier upgrade, Active Devices manager (revoke device), Change PIN.

### Part B — Next.js Admin Backoffice (`admin-web/`)
1. **Editorial Light Design System (`admin-web/src/styles/`):**
   - Tailwind CSS v4 tokens (`#FAF9F6` warm alabaster canvas, `#FFFFFF` surface, `#E6E4DD` 1px borders, `#121417` obsidian ink, `#9A7B3E` champagne-dark accents, `Inter` + `JetBrains Mono` `tabular-nums`).
   - Generated TypeScript types & client via `openapi-typescript` + `openapi-fetch` from `backend/openapi.json`.
   - Admin Login with Email + Password + 6-digit TOTP input (`HttpOnly` cookie session).
2. **Complete Admin Operational Pages:**
   - **Ledger Health & Reconciliation:** Live cards for `Global Net Sum (0)`, `Wallet Drift Count (0)`, `Audit Hash Chain (VALID)`, historical runs table, and `Run Reconciliation Now` button.
   - **Maker-Checker Approval Queue:** Pending queue with payload diff drawer; Approve/Reject buttons explicitly disabled with clear tooltip when `currentAdmin.id === req.maker_admin_id`.
   - **e-KYC Document Reviewer:** Queue + secure ephemeral document viewer overlaid with subtle `admin_email + timestamp` watermark + Maker action to submit Approve/Reject request.
   - **Risk & Fraud Cases:** Filterable by severity (`CRITICAL`, `HIGH`, `MEDIUM`), user context timeline, resolution actions & wallet freeze request.
   - **Ledger Explorer & Tamper-Evident Audit Viewer:** Search by `public_ref` or `user_id`, balanced DEBIT/CREDIT table, and audit hash-chain inspector.

[GUARDRAILS]
- Strictly enforce ALL anti-slop rules from `docs/design/04-aesthetic-design-system.md`: zero generic blue/purple gradients, 100% tabular numerals for money, skeleton shimmers for loading, crafted empty & error states, WCAG AA contrast.
- Mobile app MUST NEVER persist user PIN in SharedPreferences, Hive, SQLite, or SecureStorage.
- Admin web MUST NEVER store auth tokens in `localStorage`.

[VERIFICATION_COMMANDS]
- Mobile: `cd mobile && flutter pub get && flutter analyze && flutter test`
- Admin Web: `cd admin-web && pnpm install && pnpm lint && pnpm typecheck && pnpm build`
- End-to-End Smoke Verification against live `docker compose up` backend + `mock-gateway`.

[PHASE_SELF_AUDIT_CHECKLIST]
1. Does every money figure across Flutter and Next.js use tabular numerals?
2. Does Mobile receive live SSE balance updates with animated rolling counter when `mock-gateway` settles a deposit?
3. Does Virtual Card 3D tilt, freeze transition, and biometric-gated 30s PAN reveal work cleanly?
4. Does Admin Web enforce Maker-Checker UI guard AND display decrypted e-KYC documents with admin watermark?
5. Do `flutter analyze`, `flutter test`, `pnpm lint`, `pnpm typecheck`, and `pnpm build` ALL exit 0?
