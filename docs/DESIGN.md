# Hermes Enterprise Memory Server — Dokumen Perancangan

Status: DISETUJUI LEA dengan perubahan (13 Des 2026 malam) — dashboard
premium anti-template + pasang agent skills dulu, lalu Fase 0 & 1.
Keputusan yang belum dijawab Lea memakai rekomendasi: nama
`hermes-memory-server`, frontend Svelte, embedding API
OpenAI-compatible + fallback tanpa embedding, user_id utama `lea`,
ekstraksi entitas manual/keyword dulu (LLM menyusul).
Tanggal: 13 Desember 2026
Environment pengembangan (VM Muse): SIAP — rustc/cargo 1.100.1, gcc 13.3.0,
build-essential, pkg-config, libssl-dev, libsqlite3-dev 3.45.1,
Node v24.22.1 + npm 10.9.4, git 2.43.0, gh 2.102.0, podman 4.9.3.

## 1. Tujuan

Satu binary Rust ringan (target RAM < 100 MB) yang menjadi memori jangka
panjang Hermes Agent: MCP server (stdio + HTTP/SSE) dan Web Dashboard
interaktif dalam proses yang sama. Di-deploy di VPS RAM 4 GB via Podman,
diakses lewat Tailscale. Pengembangan dan uji coba di VM Muse, lalu
di-push ke GitHub.

## 2. Persyaratan kunci

### 2.1 Unified Identity lintas konektor
- Semua akses (Telegram, CLI, dashboard, API) secara default memetakan ke
  SATU `user_id` utama (dikonfigurasi sekali, mis. `lea`), kecuali
  dinyatakan lain secara eksplisit.
- Setiap memori dan checkpoint menyimpan metadata asal: `channel`
  (telegram/cli/dashboard/api), `session_id`, `model` (LLM yang dipakai),
  dan `source` (profil agent Hermes). Channel adalah FILTER opsional,
  bukan partisi: pencarian secara default melintasi semua channel,
  sehingga konteks dari Telegram langsung terlihat di CLI dan sebaliknya.

### 2.2 Working Context / Session Handoff
- `memory_save_checkpoint`: menyimpan ringkasan konteks aktif terakhir —
  topik berjalan, ringkasan, status progres, variabel/file terkait (JSON),
  dan `next_action`. Berversi; checkpoint terbaru per user_id (+ namespace
  opsional) adalah yang aktif.
- `memory_resume_context`: satu panggilan di awal sesi / saat ganti model
  mengembalikan checkpoint terakhir + memori paling relevan (hybrid search
  dengan benih topik/ringkasan checkpoint) + memori terbaru. Model LLM
  baru langsung paham konteks tanpa mengulang percakapan.
- Dashboard menampilkan panel "Active Context & Session Handoff": lihat
  dan edit checkpoint aktif, riwayat checkpoint, channel/model sesi
  terakhir.

### 2.3 Fitur memory enterprise
- Hybrid storage SQLite: sqlite-vec (vector), FTS5 (keyword), tabel
  entities & relations (knowledge graph).
- Embedding fleksibel: provider OpenAI-compatible (OpenRouter dll.),
  model lokal ringan (opsional, feature flag), atau mode tanpa embedding
  (FTS5 + graph saja) sebagai fallback.
- Auto-deduplication/consolidation: hash konten untuk duplikat persis,
  kemiripan vektor untuk duplikat dekat (merge/update), fakta baru yang
  bertentangan menandai memori lama sebagai superseded.
- Temporal decay: skor relevansi menggabungkan kemiripan semantik, BM25,
  kedekatan graph, kebaruan waktu, frekuensi akses, dan importance.
- Isolasi namespace/tags per ruang kerja (SEKOLAH, KULIAH_UT,
  CREATOR_STUDIO, PERSONAL, dst.).

### 2.4 MCP Tools untuk Hermes Agent
`memory_add`, `memory_search` (hybrid), `memory_graph_query`,
`memory_update`, `memory_delete`, `memory_consolidate`,
`memory_save_checkpoint`, `memory_resume_context` (+ `memory_stats`).

### 2.5 Dashboard
Web UI modern ter-embed di binary (rust-embed): visualisasi Knowledge
Graph interaktif, Memory Explorer (CRUD, filter namespace/channel,
inspect skor vector/graph), panel Active Context & Session Handoff,
statistik penggunaan.

### 2.6 Bundling produksi
Folder `hermes-integration/` di repo berisi skill Hermes, contoh config
MCP (stdio dan HTTP/SSE via IP Tailscale), Containerfile,
podman-compose.yml, dan install-vps.sh (satu skrip di VPS: build
container Podman + pasang skill ke Hermes).

## 3. Struktur folder proyek (usulan)

```
hermes-memory-server/
├── Cargo.toml                  # workspace
├── crates/
│   ├── memory-core/            # engine: SQLite, hybrid search, graph,
│   │                           # dedup/consolidation, decay, embedding
│   ├── memory-mcp/             # server MCP (rmcp): stdio + HTTP/SSE, tools
│   ├── memory-dashboard/       # API axum + aset frontend ter-embed
│   └── hermes-memory/          # binary utama: config, CLI, wiring
├── frontend/                   # Svelte + Vite (build -> di-embed)
│   ├── src/                    # Graph, Explorer, Active Context, Stats
│   └── package.json
├── hermes-integration/
│   ├── skills/enterprise-memory/SKILL.md
│   ├── hermes-config-snippet.yaml
│   ├── Containerfile           # multi-stage, image final sangat kecil
│   ├── podman-compose.yml      # bind IP Tailscale, volume data
│   └── install-vps.sh
├── docs/
│   └── DESIGN.md               # dokumen ini
├── config.example.toml
└── README.md
```

## 4. Skema SQLite (usulan)

- `memories`: id, user_id, namespace, content, summary, importance,
  content_hash, channel, session_id, model, source, metadata (JSON),
  superseded_by, created_at, updated_at, last_accessed_at, access_count.
- `memories_fts`: tabel virtual FTS5 atas content + summary.
- `memory_vectors`: tabel virtual sqlite-vec (vec0), embedding per memory.
- `entities`: id, user_id, namespace, name, type, description.
- `relations`: id, source_entity, target_entity, relation_type,
  memory_id, weight, created_at.
- `memory_entities`: penghubung memori <-> entitas.
- `tags` + `memory_tags`.
- `checkpoints`: id, user_id, namespace, topic, summary, progress,
  context (JSON: variabel/file terkait), next_action, channel,
  session_id, model, created_at.

Catatan teknis: rusqlite dengan SQLite bundled + ekstensi sqlite-vec
dimuat statis, supaya binary mandiri tanpa dependensi sistem di VPS.

## 5. Skor hybrid search (usulan)

Skor akhir = gabungan ternormalisasi dari: kemiripan vektor (cosine),
BM25 FTS5, kedekatan graph (entitas bersama), temporal decay
(kebaruan x frekuensi akses), dan importance. Bobot dapat dikonfigurasi;
dashboard Memory Explorer menampilkan rincian skor per hasil.

### 5.1 Terimplementasi di Fase 2 (13 Des 2026)

- Semua komponen di [0,1]. Total = rata-rata terbobot atas komponen
  yang HADIR; sinyal opsional yang absen (vektor/keyword/graph)
  bobotnya didistribusikan ulang, bukan dinilai nol — mode tanpa
  embedding tidak dihukum. Bobot default: vector 0.35, keyword 0.25,
  graph 0.15, temporal 0.15, importance 0.10; override per query atau
  lewat `[search.weights]` di config.toml.
- Vector: cosine sejati (dihitung dari embedding tersimpan), di-clamp
  [0,1]. Kandidat dari KNN sqlite-vec.
- Keyword: BM25 dipetakan kurva saturasi `s/(1+s)`, s = -bm25
  (bm25 -1 → 0.5, -4 → 0.8, -9 → 0.9).
- Graph: entitas yang namanya muncul di teks query jadi jangkar;
  memori yang berbagi entitas jangkar dapat skor penuh bertingkat
  `x/(x+1)` dengan x = entitas bersama + 0.5 × entitas tetangga 1-hop.
  Query tanpa entitas → komponen graph absen.
- Temporal decay: `recency = 0.5^(umur_hari/half_life)` dari aktivitas
  terakhir (max created/last_accessed), half-life default 30 hari;
  frekuensi akses saturasi `1-exp(-count/5)` menahan penuaan:
  `temporal = recency + access_boost × freq × (1-recency)`,
  access_boost default 0.5. Hasil search_hybrid tercatat sebagai
  akses (last_accessed_at + access_count) setelah penskoran.
- Dedup/consolidation: cosine ≥ 0.92 (config) saat add → merge ke
  baris lama (konten terbaru menang, importance max, tags union).
  Kontradiksi dinyatakan eksplisit via `supersedes` (memori lama
  ditandai superseded_by, keluar dari search default).
  `consolidate()` batch menggabungkan duplikat dekat per namespace;
  tanpa embedding memakai Jaccard token ≥ 0.85. Survivor = paling
  baru diperbarui; yang kalah ditandai superseded (jejak audit utuh),
  tags/entitasnya pindah ke survivor.
- Graph query: BFS 1–2 hop dari entitas (id/nama), filter tipe relasi
  dan namespace, plus memori terkait. Ekstraksi entitas keyword:
  nama entitas dikenal yang muncul di konten + frasa proper-noun
  berhuruf kapital (awal kalimat dilewati kecuali ALL-CAPS).
- resume_context memakai hybrid search penuh (benih topik+ringkasan
  checkpoint, embedding benih opsional).

### 5.2 Terimplementasi di Fase 3 (13 Des 2026)

- MCP server rmcp 3.13 (SDK resmi): transport stdio (`--stdio`, log
  ke stderr agar stdout murni protokol) dan streamable HTTP/SSE di
  `/mcp` satu proses dengan dashboard. Sembilan tools sesuai §2.4;
  `memory_add` menerima `entities`/`relations`/`supersedes_id` dari
  agent (server tanpa panggilan LLM tambahan). Provenance
  channel/session_id/model/source per panggilan atau default dari
  `[identity]`/env; `memory_resume_context` teruji lintas channel
  telegram→cli sekaligus ganti model.
- Konkurensi: pool 4 koneksi SQLite (config `pool_size`), tiap
  operasi di `tokio::task::spawn_blocking` — event loop tidak pernah
  terblokir FTS5/vektor/HTTP embedding. PRAGMA per koneksi:
  journal_mode=WAL, synchronous=NORMAL, busy_timeout=5000,
  foreign_keys=ON. Pembaca dashboard jalan bersama penulis konektor;
  penulis antre maksimal 5 detik, bukan SQLITE_BUSY.
- Auth ringan: `auth_token` di config / env `HERMES_MEMORY_TOKEN`
  menjadi middleware Bearer untuk `/mcp` dan API dashboard
  (termasuk /health). Tanpa token = tanpa auth. Perbandingan
  constant-time; token tidak pernah dilog.
- Host validation rmcp (anti DNS-rebinding): loopback + alamat bind
  selalu diterima; tambahan via `allowed_hosts`.
- Delete memori melepas referensi masuk: relasi kehilangan grounding
  (memory_id NULL) dan memori yang pernah di-supersede olehnya aktif
  kembali.

### 5.3 Terimplementasi di Fase 4 (13 Des 2026)

- REST API dashboard di crate `memory-dashboard` (axum) di atas
  `MemoryService` async yang sama dengan MCP: `/api/telemetry`
  (counter, mode embedding, indikator handoff channel•model
  terakhir), `/api/graph` (snapshot entitas+relasi+memori terkait,
  filter namespace/channel), CRUD `/api/memories`, `POST
  /api/search` (hybrid + ScoreBreakdown), `/api/checkpoints`
  (riwayat + buat versi baru), `/api/entities/{id}/memories`,
  `/api/consolidate`. Tulis dari dashboard berprovenance
  channel=dashboard. Checkpoint append-only: edit = versi baru.
- Auth split: shell/aset statis publik (agar UI bisa meminta
  token), `/api/*` + `/health` + `/mcp` di balik Bearer opsional.
  Respons 401 memicu modal token; token disimpan di localStorage.
- Frontend Svelte 5 runes + Tailwind v4 di `frontend/`, bundle
  ter-embed via rust-embed (total ±110 KB gzip termasuk font
  Space Grotesk + JetBrains Mono subset latin). Build frontend
  harus jalan sebelum `cargo build` release; build.rs menjamin
  placeholder agar cargo build tidak bergantung npm.
- Graph canvas custom (tanpa library): simulasi fisika spring
  bisa diinterupsi, zoom/pan/drag, hover highlight tetangga,
  filter namespace/channel instan client-side, auto-fit saat
  pertama termuat, node memori sebagai satelit berlian warna
  channel. Inspector slide-over entitas/memori dengan edit +
  delete langsung ke SQLite. Explorer = playground hybrid search
  dengan Score Breakdown Bar monospace. Panel Active Context
  menampilkan checkpoint aktif + riwayat + form edit/buat.
- Verifikasi: seed demo 20 memori/35 entitas/25 relasi/2
  checkpoint lintas channel+namespace+model lewat REST API
  (`tools/seed-demo.py`), screenshot headless 1440×900 di
  `screenshots/` (graph, inspector, explorer, auth), 0 error
  console dan 0 request gagal. Binary release 14 MB.

### 5.4 Polishing Fase 4 (13 Des 2026)

- Graph memakai curved quadratic edge deterministik; label relasi
  fokus digambar sebagai pill hairline dengan offset normal dan
  relaksasi anti-tabrakan, repulsion near-field diperkuat agar hub
  padat tidak menumpuk label.
- Edit/Delete berlabel tampil langsung di Inspector (entitas, memori,
  kartu memori terkait) dan kartu Explorer. Endpoint entitas
  `PUT/DELETE /api/entities/{id}` ditambahkan; delete entitas
  menghapus relasi/link graph tetapi memori terkait tetap tersimpan.
- UI hybrid: istilah teknis tetap Inggris, ikon info membuka
  tooltip Bahasa Indonesia untuk tiap komponen Score Breakdown
  (termasuk Vector `—` saat embedding API belum aktif), panel
  Active Context, dan indikator Session Handoff.
- Panel Active Context memiliki Edit dan + New berdampingan;
  keduanya append-only sehingga riwayat checkpoint tetap utuh.

### 5.5 Live Neural Pulse (13 Des 2026)

- Backend: `tokio::sync::broadcast` di `MemoryService`; setiap tool
  MCP dan operasi REST setara memancarkan event JSON ringan
  (`activity` recall/write/checkpoint, `tool`, `channel`,
  `session_id`, `model`, `namespace`, `entity_ids`, `memory_ids`,
  `relation_ids`, `timestamp`). `GET /api/events` menyiarkannya via
  SSE; auth Bearer header ATAU `?token=` (EventSource tidak bisa
  set header; dibandingkan constant-time, tidak pernah dilog).
  Event fire-and-forget: dashboard absen/lambat tidak pernah
  memblokir operasi memori (receiver lagging melewatkan pulsa).
- Frontend: EventSource dengan reconnect backoff manual; partikel
  listrik mengalir sepanjang curved edge menuju node aktif +
  pulse glow ring beberapa detik. Cyan `#22d3ee` = recall
  (search/graph/resume), emerald `#34d399` = write/checkpoint.
  Tombol SIMULATE PULSE + indikator PULSE LIVE di sudut kanvas;
  `prefers-reduced-motion` mematikan partikel (glow statis saja);
  partikel dibatasi (maks 260) agar tetap 60fps ringan.
- Verifikasi: dashboard headless terbuka sementara tool MCP
  sungguhan dipanggil (`memory_search` telegram → pulsa cyan;
  `memory_add` → pulsa emerald), screenshot
  `screenshots/fase4-pulse-recall.png` +
  `fase4-pulse-write.png`, 0 error console/request gagal.

### 5.6 Terimplementasi di Fase 5 (13 Des 2026)

- `hermes-integration/`: `skills/enterprise-memory/SKILL.md`
  (resume otomatis awal sesi/ganti model, simpan fakta + checkpoint
  latar belakang, namespace per ruang kerja, entities/relations/
  supersedes_id disuplai agent), `hermes-config-snippet.yaml`
  (stdio + HTTP/SSE via IP Tailscale, placeholder jelas),
  `Containerfile` multi-stage (node frontend → rust builder →
  debian-slim non-root + healthcheck), `podman-compose.yml`
  (bind IP Tailscale, volume DB persisten, env token, batas
  memori/CPU ramah VPS 4 GB), `install-vps.sh` idempoten (token
  acak sekali, tidak menimpa .env/DB, skill dicadangkan sebelum
  diperbarui, verifikasi /health di akhir).
- Uji Podman lokal di VM pengembangan sebelum deploy apa pun;
  push GitHub dan deploy VPS menunggu keputusan Lea.

## 6. Rencana implementasi bertahap

- Fase 0 — Scaffolding workspace Cargo, config, logging, health endpoint.
- Fase 1 — memory-core: skema, CRUD, FTS5, sqlite-vec, trait embedding
  + provider API OpenAI-compatible, mode tanpa embedding.
- Fase 2 — Hybrid search + temporal decay, dedup/consolidation,
  entities/relations + graph query.
- Fase 3 — MCP server rmcp: transport stdio dan HTTP/SSE, semua tools
  termasuk checkpoint/resume; uji dengan klien MCP.
- Fase 4 — Dashboard: API axum, frontend Svelte (graph, explorer,
  active context, stats), embed ke binary.
- Fase 5 — hermes-integration: SKILL.md, config snippet, Containerfile,
  podman-compose, install-vps.sh; uji build + run container lokal
  dengan podman di VM ini.
- Fase 6 — Dokumentasi final, push GitHub (menunggu keputusan repo).

Setiap fase diakhiri laporan + verifikasi (build bersih, tes jalan)
sebelum lanjut. Tidak ada yang di-deploy ke VPS atau di-push ke GitHub
tanpa persetujuan Lea.

## 7. Keputusan yang dibutuhkan dari Lea

1. Nama proyek/repo (usulan: `hermes-memory-server`).
2. Frontend: Svelte (rekomendasi, bundle kecil, konsisten dengan
   dashboard Hermes sebelumnya) vs React vs HTMX.
3. Embedding default: API OpenRouter (perlu API key di VPS) vs model
   lokal (binary/RAM lebih besar) vs mulai tanpa embedding dulu.
4. Nilai `user_id` utama (usulan: `lea`).
5. Ekstraksi entitas/relasi: dibantu LLM via API, atau mulai manual/
   keyword dulu dan LLM menyusul.

## 8. Standar desain dashboard (Fase 4) — "Neural Telemetry & Precision Lab"

Arahan Lea (13 Des 2026): dashboard premium, artistik, sangat interaktif,
jauh dari kesan template AI pasaran. Estetika terinspirasi Linear,
Raycast, dan Palantir Foundry — BUKAN dashboard admin generik.

### 8.1 Agent skills terpasang (project skills di `.agents/skills/`)

| Domain | Skill | Sumber | Audit skills.sh |
|---|---|---|---|
| UI/UX & estetika | ui-ux-pro-max | nextlevelbuilder/ui-ux-pro-max-skill | Safe, 0 alerts, Low Risk |
| UI/UX & estetika | frontend-design | anthropics/skills | Safe, 0 alerts, Low Risk |
| Motion design | review-animations (+STANDARDS.md) | emilkowalski/skills | Safe, 0 alerts, Low Risk |
| Svelte | svelte-core-bestpractices | sveltejs/ai-tools (resmi Svelte) | Safe, 0 alerts, Low Risk |
| Tailwind | tailwind-css-patterns | giuseppe-trisciuoglio/developer-kit | Safe, 0 alerts, Low Risk |
| Rust backend | rust-systems-programming | manutej/luxor-claude-marketplace | Safe, 0 alerts, Low Risk |
| MCP server | mcp-builder | anthropics/skills | Safe, 0 alerts, Med Risk (1 isu Snyk) |
| Skill authoring | skill-authoring | grafana/skills | Safe, 0 alerts, Low Risk |

Ditolak: `github/awesome-copilot@rust-mcp-server-generator` — audit
Gen Agent Trust Hub FAIL / CRITICAL; langsung dihapus, tidak dipakai.
Script di dalam skill (mis. `ui-ux-pro-max/scripts/*.py`) TIDAK
dijalankan; hanya instruksi Markdown + referensi yang dibaca.

### 8.2 Arah visual

- Palet deep obsidian/slate sebagai fondasi; permukaan berlapis sangat
  tipis bedanya, dipisahkan hairline borders 1px — bukan kartu-kartu
  rounded identik dengan shadow seragam (anti pola "SaaS-card kit",
  dari skill frontend-design).
- Aksen warna SEMANTIK, bukan dekoratif: tiap tipe entitas punya warna
  tetap; skor relevansi punya skala warna sendiri; channel
  (telegram/cli/dashboard) punya penanda warna konsisten di seluruh UI.
  Warna tidak pernah jadi satu-satunya pembawa makna (ui-ux-pro-max:
  charts & data — selalu ada label/ikon pendamping).
- Token warna semantik di satu tempat (CSS variables / Tailwind theme),
  tidak ada hex mentah tersebar di komponen (ui-ux-pro-max prioritas 6).
- Tipografi: font geometris modern untuk UI + font monospace khusus
  data presisi — skor vektor, timestamp, ID sesi, hash. Skala tipe
  disengaja, bukan default; label tidak melulu ALL-CAPS tracked-out
  (frontend-design: itu tell template).
- Ikon vektor (Lucide) satu gaya stroke konsisten, tanpa emoji sebagai
  ikon struktural (ui-ux-pro-max pro-rules).
- Kontras teks normal ≥ 4.5:1 di permukaan gelap; border/divider tetap
  terlihat di tema gelap (ui-ux-pro-max pro-rules).

### 8.3 Knowledge Graph sebagai pusat visual

- Kanvas graph adalah elemen utama layar pertama, bukan widget samping.
- Interaksi penuh: zoom, pan, drag node dengan simulasi fisika halus
  (spring, bisa diinterupsi di tengah gerak — review-animations:
  interruptibility), filter per namespace/channel, klik node membuka
  slide-over inspector berisi memori terkait + rincian skor.
- Hover node/edge menonjolkan tetangga langsung dan meredupkan sisanya;
  hover motion hanya di perangkat pointer halus
  (`@media (hover: hover) and (pointer: fine)`).

### 8.4 Micro-interactions & motion (dari review-animations/STANDARDS)

- Setiap animasi harus punya alasan: konsistensi spasial, indikasi
  state, feedback, atau mencegah perubahan mendadak. Yang tidak
  beralasan dihapus, bukan dipercantik.
- UI di bawah 300ms; drawer/inspector slide-over adalah pengecualian
  terdokumentasi. Easing masuk/keluar ease-out atau kurva kustom kuat;
  ease-in di UI dilarang. Tidak ada `transition: all`.
- Hanya properti GPU: transform + opacity. Tidak menganimasi
  width/height/margin/top/left.
- Origin fisik benar: popover/dropdown membesar dari pemicunya;
  tidak pernah dari scale(0) — mulai scale(0.95)+opacity.
- Gerakan yang sering dilihat (tab, filter, keyboard) minim/tanpa
  animasi; momen langka (pertama kali graph termuat) boleh punya satu
  sekuens orkestrasi tunggal — bukan fade-slide di semua elemen
  (frontend-design: scattered effects = kesan AI-generated).
- `prefers-reduced-motion` dihormati: gerakan diganti opacity/warna.
- Loading elegan: skeleton hairline + indikator presisi (bukan spinner
  generik), tanpa layout shift (CLS < 0.1, ui-ux-pro-max prioritas 3).

### 8.5 Implementasi frontend (Svelte + Tailwind)

- Svelte 5 runes ($state/$derived/$effect/$props), tanpa fitur legacy
  (svelte-core-bestpractices). Komponen modular per panel: Graph,
  Explorer, ActiveContext, Stats, Inspector.
- Tailwind dengan design token terpusat; bundle dijaga super ringan
  karena di-embed ke binary Rust (target total aset < 500 KB gzip).
- Aksesibilitas lantai dasar: navigasi keyboard, focus ring terlihat,
  aria-label pada kontrol ikon, target sentuh ≥ 44px di mobile
  (ui-ux-pro-max prioritas 1–2).
