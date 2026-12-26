# 04 — Aesthetic Design System (Obsidian & Champagne Mobile + Editorial Light Admin)

> [!IMPORTANT]
> Estetika adalah syarat mutlak proyek ini. AI builder agent **dilarang** memakai template default Flutter Material biru/ungu atau dashboard admin neon generik. Setiap layar wajib mematuhi token warna, tipografi tabular, batas permukaan (*hairline borders*), dan spesifikasi gerak (*motion physics*) berikut.

---

## 1. Mobile App (Flutter) — "Obsidian & Champagne Fintech"

**Referensi Estetika:** Revolut Ultra, Mercury, Apple Wallet — tenang, mewah, presisi tinggi, fokus mutlak pada angka saldo dan kejelasan aksi finansial.

### 1.1 Color Tokens (`AureliaColors` ThemeExtension)

| Token | Hex | Penggunaan |
| :--- | :--- | :--- |
| `bgCanvas` | `#090A0D` | Latar belakang utama (*obsidian* pekat, bukan `#000000` murni agar OLED smearing minim) |
| `bgSurface1` | `#12141A` | Kartu saldo, container list transaksi, bottom sheet |
| `bgSurface2` | `#1A1D26` | Elevated card, input aktif, modal konfirmasi |
| `borderHairline` | `#FFFFFF` @ 8% opacity (`#14FFFFFF`) | Garis batas 1px tipis yang memberi presisi arsitektural tanpa bayangan berlebihan |
| `accentChampagne` | `#D8BC88` | Aksen utama (*primary CTA*, highlight kartu premium, active tab indicator) |
| `accentChampagneBright` | `#EDD8AE` | Shimmer highlight kartu virtual, pressed state |
| `textPrimary` | `#F5F6F8` | Nominal saldo, judul utama |
| `textSecondary` | `#9CA3B2` | Label metadata, timestamp, deskripsi sekunder |
| `textMuted` | `#5E6575` | Placeholder, caption halus |
| `semanticInflow` | `#22C58B` | Dana masuk (`+Rp 250.000`), status `COMPLETED` / `VERIFIED` |
| `semanticOutflow` | `#F5F6F8` | Dana keluar normal (pakai putih bersih — **jangan merah!** Merah hanya untuk error/blokir) |
| `semanticHold` | `#EAB354` | Dana tertahan (`PENDING` / `HOLD` / Withdraw diproses) |
| `semanticDanger` | `#E55353` | Error validasi, fraud alert, kartu dibekukan (`FROZEN`), gagal transaksi |

### 1.2 Typography & Tabular Numerals (Wajib)
- **Display / Balance Font:** `Plus Jakarta Sans` atau `Satoshi` (Weight `600`/`700`, tight tracking `-0.03em` pada nominal saldo utama).
- **Body & UI Font:** `Inter` (Weight `400`/`500`/`600`).
- **Mono / Card Number / Public Ref:** `JetBrains Mono` (untuk `TRX-...`, nomor rekening 12 digit, dan PAN Virtual Card).
- **Aturan Wajib Angka Uang:** **SEMUA** angka saldo, nominal mutasi, limit, dan grafik **wajib** memakai `fontFeatures: [FontFeature.tabularFigures()]` agar digit sejajar vertikal dan tidak "bergetar" saat animasi *rolling balance counter* berjalan!

### 1.3 Signature Components & Motion Craft (Impeller 120fps)

1. **Hero Balance Card & Real-Time Counter:**
   - Saat event SSE `wallet.balance_updated` datang, nominal saldo beranimasi dengan *odometer/rolling counter* (`350ms`, `Curves.easeOutCubic`) disertai *subtle champagne glow pulse* 1x dan *light haptic feedback* (`HapticFeedback.lightImpact()`).
   - Tombol toggle **Privacy Blur** (mask saldo menjadi `Rp •••••••` dengan blur halus).
2. **Interactive 3D-Tilt Virtual Card:**
   - Kartu virtual hitam metalik (*brushed obsidian* + garis foil champagne) merespons *gyroscope/pointer tilt* (maks ±8°) dengan efek refleksi specular (*CustomPainter / Impeller shader*).
   - Tombol **Freeze Card** memicu transisi desaturasi + overlay *frosted ice hairline* instan (`280ms`).
   - Reveal PAN/CVV wajib memicu **Biometric Sheet** terlebih dahulu, lalu otomatis tertutup kembali setelah 30 detik.
3. **Pockets (Kantong Tabungan) Carousel:**
   - Kartu horizontal dengan *progress ring/bar* tipis (2px champagne), ikon minimalis monokrom, dan badge gembok jika `is_locked == true`.
4. **Recipient Inquiry & Slide-to-Confirm Transfer Sheet:**
   - Setelah input `@handle`/rekening/scan QR, tampilkan kartu penerima berbingkai hairline dengan avatar & nama ter-masking (`B*** S******`) + rincian transparan (Nominal + Fee + Total).
   - Otorisasi menggunakan **Biometric Prompt** (atau fallback **Custom Tactile 6-Digit PIN Pad** dengan animasi *shake* horizontal saat salah PIN + indikator sisa percobaan).
5. **Digital Receipt (Struk Visual Premium):**
   - Tampilan seperti kartu struk butik gelap dengan efek tepi *perforated/notched* halus, tombol **Share Receipt Image** & **Copy Reference (`TRX-...`)**.
6. **Cashflow Analytics:**
   - Grafik spline bersih (`accentChampagne` untuk inflow, garis tipis netral untuk outflow) dengan *interactive scrub tooltip* ber-haptic tick, plus breakdown kategori minimalis.

---

## 2. Admin Backoffice Web (Next.js) — "Editorial Light FinOps"

**Referensi Estetika:** Stripe Dashboard, Linear Light, Wise Ops — ruang napas lega, kontras baca super tajam untuk auditor & compliance officer yang bekerja berjam-jam.

### 2.1 Color Tokens (Tailwind CSS v4 `@theme`)

| Token | Hex | Penggunaan |
| :--- | :--- | :--- |
| `--bg-canvas` | `#FAF9F6` | Warm alabaster canvas (nyaman di mata, tidak menyilaukan seperti `#FFFFFF` datar) |
| `--bg-surface` | `#FFFFFF` | Panel tabel, kartu KPI, detail drawer |
| `--border-subtle` | `#E6E4DD` | Border 1px tegas untuk pemisahan hierarki tanpa drop-shadow berat |
| `--ink-primary` | `#121417` | Teks utama, angka ledger |
| `--ink-secondary` | `#5B616E` | Label kolom, metadata |
| `--accent-obsidian` | `#16181D` | Primary CTA, navigasi aktif |
| `--accent-champagne-dark` | `#9A7B3E` | Highlight status pending / maker-checker badge |
| `--status-clean` | `#0F766E` / bg `#ECFDF5` | Reconciliation `CLEAN`, KYC `APPROVED` |
| `--status-warn` | `#B45309` / bg `#FFFBEB` | `PENDING_APPROVAL`, `MEDIUM` risk |
| `--status-critical` | `#B91C1C` / bg `#FEF2F2` | `DRIFT_DETECTED`, `CRITICAL` fraud, `AUDIT_CHAIN_BROKEN` |

### 2.2 Layout & Functional Craft
- **Typography:** `Inter` (UI) + `JetBrains Mono` (`tabular-nums`) untuk semua kolom nominal, `wallet_seq`, `transaction_id`, dan `entry_hash`.
- **Halaman Wajib Admin Backoffice:**
  1. **Executive Ledger Health:** Status rekonsiliasi terakhir (Global Net Sum = `0`, Wallet Drift = `0`, Audit Hash Chain = `VALID`), grafik TPS & volume transaksi, tombol *Trigger Manual Reconciliation*.
  2. **Maker-Checker Approval Queue:** Daftar pengajuan tertunda dengan *side-by-side diff*, tombol Approve/Reject **otomatis disabled** dengan penjelasan eksplisit jika `current_admin.id == maker_admin_id`.
  3. **e-KYC Document Review:** Viewer aman untuk dokumen KTP & Selfie (di-stream dari backend hasil dekripsi AES-GCM secara *ephemeral*, dilengkapi watermark `admin_email + timestamp` di overlay UI).
  4. **Risk & Fraud Case Queue:** Filter by severity, timeline aktivitas user, tombol satu klik ajukan *Wallet Freeze* (masuk ke Maker-Checker atau instant freeze sesuai role).
  5. **Ledger Explorer & Audit Log Verifier:** Pencarian berdasarkan `public_ref` / `user_id`, visualisasi pasangan DEBIT/CREDIT yang seimbang, dan status integritas *hash-chain*.

---

## 3. Anti-Slop Checklist (Wajib Diverifikasi di Fase 6 & 7)

- [ ] **Zero Generic Blue/Purple Gradients** di Mobile maupun Admin.
- [ ] **100% Tabular Numerals** pada seluruh angka uang, persentase, dan urutan seq.
- [ ] **Skeleton Shimmer** (halus obsidian/warm-grey) pada seluruh state loading — dilarang spinner default polos di tengah layar kosong.
- [ ] **Empty & Error States Dirancang Penuh** (ilustrasi garis minimalis + pesan jelas + tombol aksi, tidak pernah layar putih/hitam kosong).
- [ ] **WCAG AA Contrast** (>= 4.5:1 teks normal, >= 3:1 teks besar & elemen interaktif) terverifikasi pada kedua tema.
