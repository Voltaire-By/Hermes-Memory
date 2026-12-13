#!/usr/bin/env python3
"""Seed demo data for the hermes-memory dashboard via the real REST API.

Usage: seed-demo.py [base_url]   (default http://127.0.0.1:8765)
Token: HERMES_MEMORY_TOKEN env, when the server requires auth.
Refuses to seed a non-empty database unless --force is given.
"""
import json
import os
import sys
import urllib.request

BASE = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else "http://127.0.0.1:8765"
FORCE = "--force" in sys.argv
TOKEN = os.environ.get("HERMES_MEMORY_TOKEN")


def call(method, path, payload=None):
    req = urllib.request.Request(
        BASE + path,
        method=method,
        data=json.dumps(payload).encode() if payload is not None else None,
        headers={
            "Content-Type": "application/json",
            **({"Authorization": f"Bearer {TOKEN}"} if TOKEN else {}),
        },
    )
    with urllib.request.urlopen(req) as resp:
        return json.loads(resp.read())


def mem(content, namespace, channel, model, importance=0.6, tags=(), entities=(), relations=(), summary=None):
    return {
        "content": content,
        "namespace": namespace,
        "channel": channel,
        "model": model,
        "importance": importance,
        "tags": list(tags),
        "summary": summary,
        "entities": [{"name": n, "type": t} for n, t in entities],
        "relations": [
            {"source": s, "target": t, "relation_type": r} for s, t, r in relations
        ],
    }


SONNET = "claude-sonnet-4.5"
OPUS = "claude-opus-4.5"

MEMORIES = [
    # ---- SEKOLAH ----
    mem("Sinkronisasi Dapodik semester genap ditutup 31 Januari. Validasi rombel hampir beres, tinggal data PTK yang masih merah di dua guru honorer.",
        "SEKOLAH", "telegram", SONNET, 0.92, ["dapodik", "deadline"],
        [("Dapodik", "system"), ("Operator Sekolah", "person")],
        [("Operator Sekolah", "Dapodik", "mengelola")]),
    mem("Jadwal piket guru semester genap sudah ditempel di ruang guru. Lea kebagian piket hari Selasa dan Kamis pagi.",
        "SEKOLAH", "cli", OPUS, 0.45, ["jadwal"],
        [("Jadwal Piket", "concept"), ("Ruang Guru", "place")],
        [("Jadwal Piket", "Ruang Guru", "ditempel di")]),
    mem("Dana BOS reguler tahap 1 sudah cair. Prioritas belanja: ATK, perawatan printer TU, dan perbaikan genteng kelas 4 yang bocor.",
        "SEKOLAH", "telegram", SONNET, 0.78, ["bos", "anggaran"],
        [("Dana BOS", "concept"), ("Bendahara Sekolah", "person")],
        [("Bendahara Sekolah", "Dana BOS", "mengelola")]),
    mem("Persiapan akreditasi: dokumen Kurikulum Merdeka dan bukti karya siswa harus rapi sebelum visitasi asesor bulan Maret.",
        "SEKOLAH", "cli", OPUS, 0.85, ["akreditasi"],
        [("Akreditasi", "event"), ("Kurikulum Merdeka", "concept")],
        [("Akreditasi", "Kurikulum Merdeka", "menilai penerapan")]),
    mem("Tiga siswa mutasi masuk minggu ini, datanya sudah diinput ke Dapodik dan menunggu persetujuan dinas.",
        "SEKOLAH", "dashboard", None, 0.55, ["dapodik", "siswa"],
        [("Dapodik", "system"), ("Data Siswa", "concept")],
        [("Data Siswa", "Dapodik", "tersimpan di")]),
    # ---- KULIAH_UT ----
    mem("Jadwal UAS Universitas Terbuka semester ini: Manajemen Pendidikan hari Sabtu pagi, Statistik Pendidikan Minggu berikutnya. Kartu ujian sudah dicetak.",
        "KULIAH_UT", "telegram", SONNET, 0.88, ["uas", "jadwal"],
        [("Universitas Terbuka", "organization"), ("UAS", "event")],
        [("UAS", "Universitas Terbuka", "diadakan oleh")]),
    mem("Tugas tutorial online (Tuton) Manajemen SDM sesi 5 belum dikerjakan, deadline Minggu malam. Materi sudah diunduh ke folder kuliah.",
        "KULIAH_UT", "cli", OPUS, 0.72, ["tuton", "deadline"],
        [("Tuton", "concept"), ("Universitas Terbuka", "organization")],
        [("Tuton", "Universitas Terbuka", "bagian dari")]),
    mem("IPK semester lalu 3,62. Nilai terendah di Statistik Pendidikan, semester ini mau ikut bimbingan belajar online sebelum UAS.",
        "KULIAH_UT", "dashboard", None, 0.6, ["nilai"],
        [("Universitas Terbuka", "organization"), ("IPK", "concept")],
        [("IPK", "Universitas Terbuka", "diterbitkan oleh")]),
    mem("SPP semester genap Universitas Terbuka sudah dibayar lunas lewat BRIVA, bukti bayar disimpan di folder kuliah.",
        "KULIAH_UT", "telegram", SONNET, 0.65, ["spp"],
        [("Universitas Terbuka", "organization"), ("SPP", "concept")],
        [("SPP", "Universitas Terbuka", "dibayarkan ke")]),
    # ---- PERSONAL ----
    mem("Set still Naka gaya baru selesai: 22 still satu karakter konsisten, rambut acak-acakan gumpalan liar, plester pipi kanan. Siap dipakai animasi Remotion tanpa 3D.",
        "PERSONAL", "telegram", SONNET, 0.9, ["kreavolta", "naka"],
        [("KREAVOLTA", "project"), ("Naka", "person")],
        [("Naka", "KREAVOLTA", "maskot")]),
    mem("Jangkar posting KREAVOLTA jam 19.00 WIB. Instagram tidak bisa dijadwalkan native untuk akun ini, jadi posting live saat Lea pegang HP; Facebook bisa terjadwal.",
        "PERSONAL", "cli", OPUS, 0.8, ["kreavolta", "jadwal"],
        [("KREAVOLTA", "project"), ("Instagram", "tool")],
        [("KREAVOLTA", "Instagram", "tayang di")]),
    mem("Suara Naka dikunci: clone VoiceStudio seed 42 untuk semua video. Ganti seed per scene dilarang karena suara berubah-ubah antar scene.",
        "PERSONAL", "cli", OPUS, 0.86, ["naka", "suara"],
        [("Naka", "person"), ("VoiceStudio", "tool")],
        [("VoiceStudio", "Naka", "menghasilkan suara")]),
    mem("Rutinitas pagi Lea: stretching 5 menit lanjut workout ringan tanpa alat 5 menit, mulai 04.20 sebelum ringkasan cuaca jam 07.00.",
        "PERSONAL", "dashboard", None, 0.58, ["rutinitas", "sehat"],
        [("Rutinitas Pagi", "concept"), ("Bagorejo", "place")],
        [("Rutinitas Pagi", "Bagorejo", "dilakukan di")]),
    mem("Rumah Lea di Desa Bagorejo, Kecamatan Gumukmas, Kabupaten Jember. Info cuaca dan jalan selalu prioritaskan Bagorejo dan Gumukmas dulu, baru Kota Jember.",
        "PERSONAL", "telegram", SONNET, 0.84, ["profil", "lokasi"],
        [("Bagorejo", "place"), ("Gumukmas", "place")],
        [("Bagorejo", "Gumukmas", "bagian dari")]),
    mem("Latihan Pramuka di Pekarangan Pramuka pukul 02.00 sampai 04.00 WIB. Pembina sempat berhalangan sakit, jadwal menyesuaikan.",
        "PERSONAL", "telegram", SONNET, 0.52, ["pramuka"],
        [("Pramuka", "organization"), ("Pekarangan Pramuka", "place")],
        [("Pramuka", "Pekarangan Pramuka", "latihan di")]),
    # ---- SYSTEM ----
    mem("VPS Lightsail Hermes: 2 vCPU, RAM sekitar 3,8 GiB, tanpa GPU. Layanan baru di-deploy via Podman dan hanya diakses lewat Tailscale.",
        "SYSTEM", "cli", OPUS, 0.87, ["vps", "infra"],
        [("VPS", "system"), ("Podman", "tool"), ("Tailscale", "tool")],
        [("Podman", "VPS", "berjalan di"), ("Tailscale", "VPS", "mengamankan akses")]),
    mem("Hermes-Commander mengoordinasikan Hermes-SD untuk sekolah, Hermes-UT untuk kuliah, dan RemoForge untuk produksi video. Spesialis melapor lewat Commander.",
        "SYSTEM", "telegram", SONNET, 0.89, ["hermes", "arsitektur"],
        [("Hermes Agent", "system"), ("Hermes-Commander", "tool"),
         ("Hermes-SD", "tool"), ("Hermes-UT", "tool"), ("RemoForge", "tool")],
        [("Hermes-Commander", "Hermes-SD", "mengoordinasikan"),
         ("Hermes-Commander", "Hermes-UT", "mengoordinasikan"),
         ("Hermes-Commander", "RemoForge", "mengoordinasikan"),
         ("Hermes-Commander", "Hermes Agent", "bagian dari")]),
    mem("Memory server Rust untuk Hermes: rmcp plus axum satu binary, SQLite hybrid sqlite-vec dan FTS5, target RAM di bawah 100 MB di VPS.",
        "SYSTEM", "dashboard", None, 0.91, ["hermes", "memory"],
        [("Hermes Agent", "system"), ("MCP", "concept"), ("SQLite", "tool")],
        [("Hermes Agent", "MCP", "memakai"), ("MCP", "SQLite", "berbasis")]),
    mem("Aturan kerja Hermes: selalu minta izin Lea sebelum mengubah atau menghapus apa pun, sudo hanya per perintah, kredensial boleh diaudit tapi nilainya tidak ditampilkan.",
        "SYSTEM", "cli", OPUS, 0.95, ["hermes", "aturan"],
        [("Hermes Agent", "system"), ("Aturan Kerja", "concept")],
        [("Aturan Kerja", "Hermes Agent", "mengatur")]),
    mem("Snapshot backup VPS belum terkonfirmasi ada. Jangan rebuild apa pun di VPS sebelum status backup jelas.",
        "SYSTEM", "telegram", SONNET, 0.82, ["vps", "backup"],
        [("VPS", "system"), ("Snapshot", "concept")],
        [("Snapshot", "VPS", "backup dari")]),
]

CHECKPOINTS = [
    {
        "topic": "Sinkronisasi Dapodik semester genap",
        "summary": "Validasi rombel hampir selesai; dua data PTK guru honorer masih merah dan menunggu perbaikan berkas dari yang bersangkutan.",
        "namespace": "SEKOLAH",
        "progress": "Rombel 100%, PTK 80% — menunggu SK honorer terbaru",
        "next_action": "Selesaikan validasi PTK lalu sinkron ulang sebelum 31 Januari",
        "context": {"file": "dapodik-validasi.xlsx", "deadline": "31 Januari", "sisa_merah": 2},
        "channel": "telegram",
        "session_id": "tg-2026-12-13-pagi",
        "model": SONNET,
    },
    {
        "topic": "Fase 4 dashboard hermes-memory-server",
        "summary": "Backend MCP selesai (9 tools, stdio + HTTP/SSE, handoff telegram ke cli terbukti). Dashboard Svelte Neural Telemetry dibangun terhubung REST API penuh.",
        "namespace": "SYSTEM",
        "progress": "Fase 0-3 selesai, 30 test lolos, binary 13 MB, RAM idle 10 MB",
        "next_action": "Review screenshot dashboard, lalu lanjut Fase 5 bundling Podman + Tailscale",
        "context": {"repo": "hermes-memory-server", "fase": 4, "db_demo": "demo.db"},
        "channel": "cli",
        "session_id": "cli-2026-12-13-malam",
        "model": OPUS,
    },
]


def main():
    telemetry = call("GET", "/api/telemetry")
    if telemetry["memories"] > 0 and not FORCE:
        print(f"database sudah berisi {telemetry['memories']} memori; pakai --force untuk tetap seed")
        return 1
    for payload in MEMORIES:
        result = call("POST", "/api/memories", payload)
        print(f"memori #{result['memory']['id']} [{payload['namespace']}/{payload['channel']}] "
              f"{payload['content'][:52]}…")
    for payload in CHECKPOINTS:
        result = call("POST", "/api/checkpoints", payload)
        print(f"checkpoint #{result['checkpoint']['id']} [{payload['channel']} • {payload['model']}] {payload['topic']}")
    telemetry = call("GET", "/api/telemetry")
    print(json.dumps({k: telemetry[k] for k in
                      ("memories", "entities", "relations", "checkpoints",
                       "last_channel", "last_model")}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
