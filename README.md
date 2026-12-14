# hermes-memory-server

Enterprise-grade MCP memory server & interactive web dashboard (Rust)
untuk Hermes Agent. Satu binary ringan: MCP server (stdio + HTTP/SSE)
dan dashboard "Neural Telemetry & Precision Lab" dalam proses yang
sama, penyimpanan hybrid SQLite (sqlite-vec + FTS5 + knowledge graph),
unified identity lintas konektor, dan session handoff
(checkpoint/resume) lintas konektor serta model LLM.

![Knowledge Graph + Active Context](screenshots/fase4-1-graph.png)

## Fitur

- **Hybrid memory** — pencarian menggabungkan kemiripan vektor
  (sqlite-vec), BM25 (FTS5), kedekatan knowledge graph, temporal
  decay (kebaruan × frekuensi akses), dan importance. Bobot sinyal
  yang absen didistribusikan ulang, jadi mode tanpa embedding tetap
  akurat. Setiap hasil menyertakan rincian skor per komponen.
- **Knowledge graph** — entitas dan relasi disuplai agent saat
  menyimpan memori (server tidak memanggil LLM tambahan); entitas
  yang berbagi satu memori otomatis terhubung edge `related_to`
  co-occurrence (menguat tiap kemunculan bersama), jadi graph tidak
  pernah jadi satelit terputus walau agent tidak mengirim relasi
  bertipe. Query
  tetangga 1–2 hop; dedup duplikat-dekat otomatis; fakta yang
  menggantikan fakta lama ditandai superseded secara eksplisit.
- **Unified identity** — satu `user_id` utama yang sama dari
  Telegram, CLI, maupun dashboard. `channel`/`session_id`/`model`
  hanya provenance dan filter opsional, bukan partisi.
- **Session handoff** — `memory_save_checkpoint` menyimpan konteks
  aktif (topik, progres, variabel/file, next action);
  `memory_resume_context` mengembalikan checkpoint terakhir +
  memori paling relevan dalam satu panggilan, sehingga berpindah
  konektor atau mengganti model LLM tidak perlu mengulang konteks.
- **9 MCP tools** — `memory_add`, `memory_search`,
  `memory_graph_query`, `memory_update`, `memory_delete`,
  `memory_consolidate`, `memory_save_checkpoint`,
  `memory_resume_context`, `memory_stats`. Transport stdio dan
  streamable HTTP/SSE (`/mcp`) via rmcp (SDK MCP resmi Rust).
- **Dashboard interaktif** — Knowledge Graph canvas (zoom, pan,
  drag fisika, hover highlight, filter namespace/channel,
  slide-over inspector dengan Edit/Delete langsung ke SQLite),
  Memory Explorer dengan Score Breakdown Bar, panel Active Context
  & Session Handoff, dan auth token prompt. Aset frontend
  (Svelte 5 + Tailwind, ±117 KB gzip) ter-embed di binary.
- **Live Neural Pulse** — saat Hermes mengakses atau menyimpan
  memori, dashboard bereaksi real-time via SSE (`/api/events`):
  aliran partikel listrik cyan saat recall, emerald saat write,
  mengalir sepanjang edge menuju node yang aktif.
- **Empat template tema** — Neural Telemetry (default, obsidian/
  cyan), Precision Light (terang ala lab), Crimson Light (terang
  krem hangat, aksen merah crimson), dan Deep Ocean (navy/teal). Pemilih tema
  di telemetry bar, berlaku seketika tanpa reload ke seluruh
  dashboard termasuk graph canvas, dan tersimpan di browser.
- **Ringan & aman** — pool koneksi SQLite (WAL, busy_timeout),
  operasi sinkron di `spawn_blocking`, auth Bearer opsional
  (`auth_token` / env `HERMES_MEMORY_TOKEN`) untuk endpoint MCP
  HTTP dan API dashboard.

![Live Neural Pulse — recall](screenshots/fase4-pulse-recall.png)

## Angka nyata (terverifikasi di VM pengembangan)

| Metrik | Nilai |
|---|---|
| Test | 35 lolos (core + MCP + dashboard API) |
| Binary release | ±14 MB |
| Image Podman | 107 MB (multi-stage, non-root) |
| RAM idle | ±10–12 MB |
| Bundle frontend | ±117 KB gzip |

Embedding default berjalan dalam mode **FTS5 + Graph** (tanpa API
key). Provider embedding OpenAI-compatible (mis. OpenRouter) bisa
diaktifkan lewat konfigurasi; kolom Vector di dashboard tampil
apa adanya saat belum aktif.

## Arsitektur ringkas

Workspace Cargo empat crate:

- `crates/memory-core` — engine: skema SQLite, hybrid search,
  graph, dedup/consolidation, decay, checkpoint/resume, embedding.
- `crates/memory-mcp` — server MCP (rmcp), 9 tools, auth Bearer,
  broadcast event untuk Live Neural Pulse.
- `crates/memory-dashboard` — REST API axum + aset Svelte ter-embed.
- `crates/hermes-memory` — binary utama: config TOML + env override.

Dokumen perancangan lengkap: [docs/DESIGN.md](docs/DESIGN.md).
Rencana berikutnya: [ROADMAP.md](ROADMAP.md).

## Menjalankan lokal

Prasyarat: Rust stable, Node 24 (untuk build frontend).

```bash
cd frontend && npm ci && npm run build && cd ..
cargo build --release
cp config.example.toml config.toml   # sesuaikan bila perlu
./target/release/hermes-memory       # http://127.0.0.1:8765
```

Mode stdio untuk Hermes lokal: `./target/release/hermes-memory --stdio`
(log ke stderr, stdout murni protokol MCP).

Data demo realistis untuk mencoba dashboard:
`python3 tools/seed-demo.py` (server harus berjalan).

## Deploy VPS (Podman + Tailscale)

Panduan lengkap step-by-step: [SETUP-VPS.md](SETUP-VPS.md).
Singkatnya, di VPS:

```bash
git clone <repo-ini> hermes-memory-server
cd hermes-memory-server
bash hermes-integration/install-vps.sh
```

Skrip itu mendeteksi IP Tailscale, membuat token acak sekali
(tidak menimpa yang sudah ada), build + menjalankan container,
memasang skill `enterprise-memory` ke Hermes, dan memverifikasi
`/health`.

## Keamanan repo

`.env`, `config.toml`, file database, dan data runtime tidak pernah
masuk Git (lihat `.gitignore`). Semua token/IP di repo adalah
placeholder atau variabel lingkungan.
