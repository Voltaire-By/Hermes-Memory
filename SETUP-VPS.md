# SETUP-VPS — hermes-memory-server di VPS (Podman + Tailscale)

Panduan ini bisa dijalankan langsung di terminal VPS, atau dibaca
Hermes Agent untuk self-setup. Semua perintah persis mengikuti isi
folder `hermes-integration/` di repo ini.

Target: server memori berjalan sebagai container Podman di VPS
(RAM 4 GB cukup; server idle ±10–12 MB), hanya terjangkau lewat
tailnet Tailscale, dilindungi Bearer token, dan Hermes Agent
terhubung sebagai klien MCP dengan skill `enterprise-memory`.

## Prasyarat

1. **Podman** terpasang di VPS:
   ```bash
   sudo apt update && sudo apt install -y podman
   podman --version
   ```
   `podman compose` juga dibutuhkan (podman-compose atau plugin
   compose bawaan). Bila belum ada: `sudo apt install -y podman-compose`
   atau `pip install podman-compose`.
2. **Tailscale** aktif dan VPS sudah login ke tailnet:
   ```bash
   tailscale ip -4        # catat IP 100.x.y.z VPS ini
   ```
   Tanpa Tailscale, skrip install akan bind ke `127.0.0.1` saja
   (dashboard hanya via SSH tunnel) — bisa dilanjutkan nanti.
3. **Git** untuk clone repo.
4. Hermes Agent terpasang (default di `~/.hermes`; bila di tempat
   lain, set `HERMES_HOME` saat menjalankan skrip install).

## Langkah 1 — Clone repo

```bash
git clone <URL-REPO> hermes-memory-server
cd hermes-memory-server
```

## Langkah 2 — Jalankan installer

```bash
bash hermes-integration/install-vps.sh
```

Skrip ini idempoten dan aman dijalankan ulang. Yang dilakukannya:

1. Mendeteksi IP Tailscale (`tailscale ip -4`) untuk bind address;
   bisa dioverride: `TAILSCALE_IP=100.x.y.z bash hermes-integration/install-vps.sh`.
2. Membuat `hermes-integration/.env` berisi `HERMES_MEMORY_TOKEN`
   acak (chmod 600) — **hanya sekali**; `.env` yang sudah ada tidak
   pernah ditimpa.
3. Mengganti placeholder `100.x.y.z` di
   `hermes-integration/podman-compose.yml` dengan IP Tailscale.
4. Build image (frontend Svelte + Rust, beberapa menit pertama
   kali) dan menjalankan container:
   `podman compose up -d --build`.
5. Memasang skill ke `$HERMES_HOME/skills/enterprise-memory/`
   (skill lama dicadangkan sebagai `SKILL.md.bak-<timestamp>`
   bila berbeda).
6. Memverifikasi `GET /health` dengan Bearer token.

Container berjalan non-root, database SQLite persisten di volume
`hermes-memory-data` (`/data/hermes-memory.db`), batas sumber daya
512 MB RAM / 1 CPU, restart `unless-stopped`.

## Langkah 3 — Verifikasi manual

Ambil token dari `.env` (jangan tampilkan ke log/chat publik):

```bash
cd hermes-memory-server
set -a; . hermes-integration/.env; set +a
TS_IP=$(tailscale ip -4 | head -1)

# Health (401 tanpa token, 200 dengan token)
curl -s -o /dev/null -w '%{http_code}\n' http://$TS_IP:8765/health
curl -fsS -H "Authorization: Bearer $HERMES_MEMORY_TOKEN" http://$TS_IP:8765/health

# MCP initialize
curl -fsS -X POST http://$TS_IP:8765/mcp \
  -H "Authorization: Bearer $HERMES_MEMORY_TOKEN" \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"cek-manual","version":"0.1"}}}'
```

Dashboard: buka `http://<IP-TAILSCALE>:8765` dari perangkat di
tailnet yang sama, masukkan token dari `.env` sekali (tersimpan di
localStorage browser).

## Langkah 4 — Hubungkan Hermes Agent

Salin blok `mcp_servers` dari
`hermes-integration/hermes-config-snippet.yaml` ke konfigurasi
Hermes, lalu sesuaikan:

- Mode A (disarankan): `transport: streamable-http`,
  `url: "http://100.x.y.z:8765/mcp"` → ganti dengan IP Tailscale
  VPS, header `Authorization: Bearer ${HERMES_MEMORY_TOKEN}`
  (token dari environment proses Hermes — jangan tulis token asli
  di file yang ter-commit).
- Sesuaikan `defaults.channel` per konektor (`telegram` / `cli`)
  dan `defaults.source` per profil agent.
- Mode B (alternatif): stdio lokal menjalankan binary langsung,
  bila Hermes dan server satu mesin.

Lalu restart Hermes Agent agar skill `enterprise-memory` dan
konfigurasi MCP terbaca.

## Langkah 5 — Uji ujung-ke-ujung

1. Dari Telegram, minta Hermes mengingat satu fakta
   (mis. "ingat: deadline Dapodik semester genap tanggal X").
2. Buka dashboard — Knowledge Graph menyala emerald (write).
3. Dari CLI, tanyakan fakta yang sama — Hermes menjawab dari
   memori, graph menyala cyan (recall), dan checkpoint/handoff
   terbaca tanpa mengulang konteks.

## Konfigurasi lanjutan (opsional)

- **Embedding API**: di `hermes-integration/.env` tambahkan
  `HERMES_MEMORY_EMBEDDING_PROVIDER=openai-compatible` dan
  `HERMES_MEMORY_EMBEDDING_API_KEY=<key>` (dan sesuaikan baris
  environment di `podman-compose.yml` bila perlu), lalu
  `podman compose up -d`. Tanpa ini server berjalan mode
  FTS5 + Graph. Perhatian: lebar vektor ditetapkan saat skema
  pertama dibuat (default 1536, atur lewat `embedding_dim` di
  config atau env `HERMES_MEMORY_EMBEDDING_DIM` SEBELUM database
  pertama dibuat, mis. 2048 untuk model berdimensi 2048). Bila
  config kemudian tidak cocok dengan lebar tabel yang sudah ada,
  server menolak start dengan pesan jelas — kembalikan
  `embedding_dim` ke nilai asal untuk memakai database lama, atau
  mulai file database baru untuk berganti dimensi (vektor lama
  tidak bisa diubah ukurannya di tempat).
- **Backup database**: salin volume saat container berhenti, atau
  `sqlite3 .backup` dari dalam container.
- **Update versi**: `git pull` lalu jalankan ulang
  `bash hermes-integration/install-vps.sh` (token, IP, dan DB
  dipertahankan).

## Opsional: plugin bridge auto-inject (hermes_memory_v2)

Agar konteks ter-inject otomatis di awal sesi Hermes (tanpa
memanggil `memory_resume_context` manual) dan `MEMORY.md`/`USER.md`
tersinkron dua arah, pasang plugin provider bridge:

```bash
mkdir -p ~/.hermes/plugins
cp -r hermes-integration/plugins/hermes_memory_v2 ~/.hermes/plugins/
```

Set `memory.provider: hermes_memory_v2` di `~/.hermes/config.yaml`,
dan environment `HERMES_MEMORY_URL` (URL server, mis. IP Tailscale
+ `:8765`) serta `HERMES_MEMORY_TOKEN` bila server ber-auth.
Detail, uji manual, dan urutan test lintas sesi:
`hermes-integration/plugins/hermes_memory_v2/README.md`.

## Troubleshooting singkat

| Gejala | Cek |
|---|---|
| `/health` tidak menjawab | `podman logs hermes-memory`; pastikan container jalan: `podman ps` |
| 401 terus | Token di header/dashboard harus sama persis dengan `HERMES_MEMORY_TOKEN` di `hermes-integration/.env` |
| Dashboard tidak terjangkau dari laptop | Perangkat harus satu tailnet; bind IP harus IP Tailscale VPS (`tailscale ip -4`), bukan 127.0.0.1 |
| Hermes tidak melihat tools | Restart Hermes setelah config/skill dipasang; cek URL `/mcp` dan header Authorization |
| Build gagal di VPS | Pastikan disk cukup (build Rust + Node); ulangi `podman compose up -d --build` dan baca error pertamanya |
| Kolom Vector tampil "—" | Normal tanpa API key embedding; server mode FTS5 + Graph |
