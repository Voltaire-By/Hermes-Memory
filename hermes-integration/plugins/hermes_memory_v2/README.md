# Plugin hermes_memory_v2 — Provider Bridge

Bridge antara Hermes Agent dan hermes-memory-server: konteks
di-inject otomatis di awal sesi (tidak perlu lagi memanggil
`memory_resume_context` manual), checkpoint tersimpan di akhir
sesi, dan `MEMORY.md` / `USER.md` tersinkron dua arah.

Bridge memakai **REST API server** (`/api/telemetry`, `/api/memories`,
`/api/search`, `/api/checkpoints`) — server ini sudah menyediakan
REST, jadi auto-inject tidak perlu lewat MCP. MCP tetap dipakai
agent untuk tool-call seperti biasa. Python 3 stdlib saja.

## Pasang

```bash
mkdir -p ~/.hermes/plugins
cp -r hermes_memory_v2 ~/.hermes/plugins/
```

Di `~/.hermes/config.yaml`:

```yaml
memory:
  provider: hermes_memory_v2
```

Environment variable (di shell/service Hermes, bukan di file repo):

| Env | Wajib | Keterangan |
|---|---|---|
| `HERMES_MEMORY_URL` | tidak | Base URL server, default `http://127.0.0.1:8765`. Di VPS biasanya IP Tailscale server + `:8765`. |
| `HERMES_MEMORY_TOKEN` | bila server ber-auth | Bearer token. Jangan tulis ke file/log. |
| `HERMES_MEMORY_CHANNEL` | tidak | Provenance channel: `telegram`, `cli`, `web`, dst. |
| `HERMES_PROFILE_DIR` | tidak | Folder berisi `MEMORY.md`/`USER.md`, default `~/.hermes`. |

## Perilaku

- **on_session_start** — cek `GET /api/telemetry`, ambil checkpoint
  terakhir + memori terbaru (atau hasil `/api/search` bila ada
  kueri), kembalikan `{"context": "..."}` untuk di-inject.
- **on_session_end** — `POST /api/checkpoints` dengan
  topic/summary/channel/session_id/model bila disediakan Hermes.
- **Import** — `MEMORY.md`/`USER.md` dipecah per heading menjadi
  memori (`channel: bridge`, tags `memory-md`/`user-md`).
  `USER.md` masuk namespace `PERSONAL`; heading `MEMORY.md`
  dipetakan heuristik (sekolah→`SEKOLAH`, kuliah→`KULIAH_UT`,
  kreavolta/naka→`CREATOR_STUDIO`, vps/hermes→`SYSTEM`, selain itu
  `PERSONAL`). Dedup content-hash di server membuat import ulang
  idempotent.
- **Export** — memori terbaru ditulis ke blok terkelola di antara
  `<!-- hermes-memory-bridge:start -->` dan
  `<!-- hermes-memory-bridge:end -->`. Tulisan manual di luar
  penanda tidak disentuh; sebelum export pertama menulis, file
  di-backup sebagai `*.md.bak-YYYYMMDD-HHMMSS`.
- **Defensif** — semua hook try/except, timeout 4 detik. Server
  mati/token salah hanya menghasilkan log ringkas; sesi Hermes
  tidak pernah gagal karena bridge.

## Asumsi API plugin Hermes

API plugin Hermes persisnya tidak terdokumentasi di repo ini, jadi
hook dibuat fleksibel (`*args, **kwargs`) dan `register(ctx)`
mencoba pola umum (`ctx.register_hook` / `ctx.on`). Bila Hermes
memanggil hook dengan nama/signature lain, sesuaikan pemetaan di
`register()` — logika bridge-nya tidak berubah. `on_session_start`
mengembalikan dict `{"context": teks}`; bila provider Hermes
mengharapkan string polos, kembalikan `text` saja.

## Uji manual (tanpa Hermes)

```bash
export HERMES_MEMORY_URL=http://127.0.0.1:8765
# export HERMES_MEMORY_TOKEN=...   # bila server ber-auth
python3 __init__.py import          # MEMORY.md/USER.md -> server
python3 __init__.py import          # kedua: semua duplikat, 0 baru
python3 __init__.py end --topic "Uji" --summary "Checkpoint uji"
python3 __init__.py start           # teks konteks auto-inject
python3 __init__.py export          # blok penanda di MEMORY.md/USER.md
python3 __init__.py sync --watch 300  # sinkron berkala tiap 5 menit
python3 __init__.py sync --dry-run    # lihat rencana tanpa menulis
```

## Urutan test lintas sesi

1. Di Telegram, minta Hermes mengingat fakta baru; akhiri sesi
   (checkpoint tersimpan oleh `on_session_end`).
2. `/new` — sesi baru harus menerima checkpoint + memori relevan
   otomatis lewat `on_session_start`, tanpa diminta.
3. Buka Web UI Hermes — konteks yang sama harus ter-inject di sana
   (channel berbeda, `user_id` sama).
4. Cek dashboard hermes-memory: checkpoint dan memori terlihat,
   Live Neural Pulse menyala saat bridge mengakses server.
