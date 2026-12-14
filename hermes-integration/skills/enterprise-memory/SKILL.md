---
name: enterprise-memory
description: Memori jangka panjang Hermes lewat hermes-memory-server (MCP). Pakai di awal setiap sesi, saat berpindah konektor (Telegram/CLI), saat mengganti model LLM, dan setiap kali ada fakta penting atau perubahan konteks yang harus diingat lintas sesi.
---

# Enterprise Memory — hermes-memory-server

Server memori ini adalah ingatan jangka panjangmu. Identitas pengguna
bersifat unified: satu `user_id` utama yang sama dari Telegram, CLI,
maupun dashboard — `channel` hanya provenance, bukan partisi. Apa yang
disimpan dari Telegram langsung bisa diingat kembali dari CLI, dan
sebaliknya, termasuk setelah model LLM berganti.


> Bila plugin bridge `hermes_memory_v2` terpasang sebagai
> `memory.provider`, checkpoint + memori relevan sudah ter-inject
> otomatis di awal sesi dan checkpoint tersimpan di akhir sesi;
> aturan di bawah tetap berlaku untuk pencarian dan penyimpanan
> fakta selama sesi berjalan.

## Aturan wajib

1. **Awal sesi / ganti konektor / ganti model:** panggil
   `memory_resume_context` SEKALI sebelum menjawab apa pun yang
   bergantung konteks. Sertakan `channel`, `session_id`, dan `model`
   yang sedang aktif. Hasilnya: checkpoint terakhir + memori paling
   relevan + memori terbaru. Lanjutkan dari `next_action` checkpoint
   bila ada, jangan meminta pengguna mengulang konteks.
2. **Sebelum menjawab dari ingatan:** panggil `memory_search` dengan
   kueri bahasa alami. Jangan mengarang fakta tentang pengguna,
   proyek, atau keputusan lama bila pencarian tidak menemukannya —
   katakan belum ada di memori.
3. **Simpan fakta penting di latar belakang** dengan `memory_add`
   tanpa menunggu diminta, untuk: keputusan, preferensi, tenggat,
   status proyek, nama orang/peran, dan koreksi dari pengguna.
   Jangan simpan basa-basi, isi percakapan mentah, rahasia
   (token/password/kredensial), atau dugaan yang belum terkonfirmasi.
4. **Checkpoint saat konteks bergeser:** panggil
   `memory_save_checkpoint` ketika topik/pekerjaan berubah, sebelum
   sesi panjang berakhir, dan setelah tonggak penting. Isi `topic`,
   `summary` ringkas, `progress`, `context` (variabel/file terkait
   sebagai JSON), dan `next_action` yang konkret.

## Namespace per ruang kerja

Pilih namespace sesuai ruang kerja aktif; jangan campur:

| Namespace       | Isi                                             |
|-----------------|-------------------------------------------------|
| `SEKOLAH`       | Dapodik, BOS, siswa/PTK, akreditasi, jadwal     |
| `KULIAH_UT`     | Tuton, UAS, tugas, IPK, administrasi UT         |
| `CREATOR_STUDIO`| KREAVOLTA, Naka, konten, produksi video         |
| `PERSONAL`      | Rutinitas, kesehatan, keluarga, preferensi      |
| `SYSTEM`        | VPS, Hermes, infrastruktur, arsitektur teknis   |

## Cara mengisi memory_add dengan benar

- `content`: satu fakta utuh yang berdiri sendiri, bahasa jelas.
- `importance`: 0.0–1.0. Keputusan/tenggat ≈ 0.8–0.95, fakta rutin
  ≈ 0.5, detail kecil ≈ 0.3.
- `entities` + `relations`: SELALU suplai entitas dan relasi yang
  kamu ekstrak sendiri (server tidak memanggil LLM tambahan).
  Contoh: entities `[{"name":"Dapodik","type":"system"},
  {"name":"Operator Sekolah","type":"person"}]`, relations
  `[{"source":"Operator Sekolah","target":"Dapodik",
  "type":"mengelola"}]`. Tipe entitas: person, project, place,
  organization, system, tool, event, concept.
- `supersedes_id`: bila fakta baru MENGGANTIKAN fakta lama yang
  bertentangan, cari dulu id lama via `memory_search`, lalu kirim
  sebagai `supersedes_id`. Jangan biarkan dua fakta bertentangan
  hidup berdampingan.
- Provenance: selalu kirim `channel` (telegram/cli/...),
  `session_id`, dan `model` aktif bila belum terpasang sebagai
  default koneksi. Bila `channel` kosong server mencatat `mcp`
  (bukan unknown), tapi channel asli jauh lebih berguna untuk
  filter dan audit.
- Relasi bertipe tetap suplai sendiri bila kamu tahu hubungannya;
  entitas yang berbagi memori otomatis mendapat edge `related_to`
  co-occurrence dari server, jadi graph tetap terhubung walau
  relasi bertipe kosong.
- Duplikat dekat digabung otomatis oleh server; tidak perlu takut
  menyimpan ulang fakta yang sama persis.

## Tool lain

- `memory_graph_query`: jelajahi hubungan antar-entitas (1–2 hop)
  saat pertanyaan menyangkut keterkaitan ("siapa terhubung ke apa").
- `memory_update` / `memory_delete`: perbaiki/hapus memori yang
  salah; delete hanya atas permintaan pengguna atau koreksi jelas.
- `memory_consolidate`: sesekali (mis. mingguan) untuk menggabungkan
  duplikat dekat per namespace.
- `memory_stats`: cek isi memori bila pengguna bertanya.

## Batasan

- Memori bukan pengganti verifikasi: untuk angka/tanggal yang akan
  ditindaklanjuti, sebutkan bahwa itu dari memori dan kapan disimpan.
- Jangan pernah menyimpan atau menampilkan token, password, API key,
  atau kredensial apa pun ke dalam memori.
- Dashboard web (Neural Telemetry) menampilkan aktivitasmu secara
  real-time: cyan saat kamu mengingat, emerald saat kamu menyimpan.
