# ROADMAP — hermes-memory-server

Status per 14 Desember 2026.

## Selesai

- **Fase 0 — Scaffolding**: workspace Cargo 4 crate, config
  TOML + env override, logging, health endpoint.
- **Fase 1 — memory-core**: skema SQLite lengkap (memories +
  provenance channel/session/model, FTS5, sqlite-vec,
  entities/relations, tags, checkpoints), CRUD unified identity,
  dedup hash, trait embedding + provider OpenAI-compatible +
  fallback tanpa embedding, checkpoint save/resume.
- **Fase 2 — Hybrid intelligence**: hybrid search berbobot
  (vector/BM25/graph/temporal/importance, redistribusi bobot
  sinyal absen), temporal decay, dedup vektor + consolidation,
  supersede eksplisit, graph query 1–2 hop, resume hybrid penuh.
- **Fase 3 — MCP server**: rmcp stdio + streamable HTTP/SSE,
  9 tools, pool koneksi + `spawn_blocking` (WAL,
  synchronous=NORMAL, busy_timeout=5000), auth Bearer opsional,
  handoff telegram → cli + ganti model terverifikasi.
- **Fase 4 — Dashboard**: Svelte 5 + Tailwind ter-embed,
  "Neural Telemetry & Precision Lab", Knowledge Graph interaktif,
  slide-over inspector CRUD, Memory Explorer + Score Breakdown,
  panel Active Context & Session Handoff, auth token prompt,
  tooltip Bahasa Indonesia.
- **Live Neural Pulse**: event SSE real-time; aliran partikel
  listrik cyan (recall) / emerald (write) di graph saat Hermes
  mengakses atau menyimpan memori, tombol Simulate Pulse.
- **Fase 5 — Bundling produksi**: `hermes-integration/`
  (SKILL.md, config snippet, Containerfile multi-stage 107 MB,
  podman-compose bind Tailscale, install-vps.sh idempoten),
  runtime terverifikasi dari rootfs image.
- **Fase 6 (persiapan) — Audit zero-secrets, dokumentasi final
  (README, SETUP-VPS, ROADMAP), git lokal.** Push GitHub dan
  deploy VPS menunggu keputusan pemilik.

Angka saat ini: 35 test lolos, binary ±14 MB, image 107 MB,
RAM idle ±10–12 MB, bundle frontend ±117 KB gzip.

## Berikutnya (belum dikerjakan)

1. **Push GitHub (private) + deploy VPS** — verifikasi runtime
   final `podman compose up` di VPS normal (VM pengembangan
   nested tidak bisa `podman run` penuh).
2. **Embedding API aktif** — uji provider ke API sungguhan
   (OpenRouter) begitu API key tersedia; jalur degradasi tanpa
   vektor sudah teruji. Perlu strategi migrasi bila dimensi
   vektor berubah dari default 1536.
3. **Ekstraksi entitas/relasi via LLM** — saat ini agent
   menyuplai entities/relations dan server punya fallback
   keyword heuristik (bisa false-positive). Opsi: ekstraksi
   LLM opsional di sisi server, tetap bisa dimatikan agar
   server ringan.
4. **Deteksi kontradiksi otomatis** — supersede saat ini
   deklarasi eksplisit agent; berikutnya kandidat kontradiksi
   disarankan otomatis untuk dikonfirmasi.
5. **Dashboard mobile** — rail kanan saat ini disembunyikan di
   bawah breakpoint lg; tata letak ponsel belum jadi fokus.
6. **Densitas pulse** — recall dengan banyak hit menghasilkan
   pulsa sangat padat; sediakan pengaturan densitas bila dirasa
   terlalu elektrik.
7. **Kandidat hybrid skala besar** — kandidat pencarian dibatasi
   cap 200; tinjau ulang strategi kandidat untuk korpus sangat
   besar.
8. **Penekanan ukuran binary** — LTO fat / opt-level s bila
   ukuran image ingin ditekan lagi (RAM idle sudah sangat
   ringan).
