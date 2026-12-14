"""hermes_memory_v2 — provider bridge untuk hermes-memory-server.

Menjembatani Hermes Agent dengan hermes-memory-server lewat REST API
server itu sendiri (/api/telemetry, /api/memories, /api/search,
/api/checkpoints). Catatan: server ini SUDAH punya REST, jadi bridge
tidak perlu MCP HTTP untuk auto-inject; MCP tetap tersedia untuk
tool-call agent seperti biasa.

Fungsi:
  on_session_start  cek telemetry, ambil checkpoint terakhir + memori
                    terbaru/relevan, kembalikan teks konteks untuk
                    di-inject ke sesi (auto-inject provider).
  on_session_end    simpan checkpoint sesi ke server.
  import_md         MEMORY.md / USER.md -> server (idempotent,
                    dedup content-hash di server).
  export_md         memori terbaru server -> blok terkelola di
                    MEMORY.md / USER.md di antara penanda bridge,
                    tanpa menimpa tulisan manual di luar penanda.

Defensif: semua hook dibungkus try/except dengan timeout pendek;
kegagalan bridge TIDAK menggagalkan sesi Hermes. Token hanya dari
env HERMES_MEMORY_TOKEN dan tidak pernah ditulis ke file/log.
Python 3 stdlib saja, tanpa dependensi pip.

CLI manual (uji tanpa Hermes):
  python3 __init__.py start|end|import|export|sync [--watch DETIK]
                      [--dry-run] [--profile-dir PATH]
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime
from pathlib import Path

MARK_START = "<!-- hermes-memory-bridge:start -->"
MARK_END = "<!-- hermes-memory-bridge:end -->"
TIMEOUT = 4.0  # detik; bridge tidak boleh menahan sesi


def _cfg() -> dict:
    return {
        "url": os.environ.get("HERMES_MEMORY_URL", "http://127.0.0.1:8765").rstrip("/"),
        "token": os.environ.get("HERMES_MEMORY_TOKEN") or None,
        "channel": os.environ.get("HERMES_MEMORY_CHANNEL", "bridge"),
        "profile_dir": Path(
            os.environ.get("HERMES_PROFILE_DIR", str(Path.home() / ".hermes"))
        ).expanduser(),
    }


def _log(msg: str) -> None:
    print(f"[hermes_memory_v2] {msg}", file=sys.stderr)


def api(method: str, path: str, payload: dict | None = None, cfg: dict | None = None):
    cfg = cfg or _cfg()
    req = urllib.request.Request(
        cfg["url"] + path,
        method=method,
        data=json.dumps(payload).encode() if payload is not None else None,
        headers={
            "Content-Type": "application/json",
            **({"Authorization": f"Bearer {cfg['token']}"} if cfg["token"] else {}),
        },
    )
    with urllib.request.urlopen(req, timeout=TIMEOUT) as resp:
        return json.loads(resp.read() or b"{}")


# ----------------------------------------------------------------------
# Auto-inject: resume context di awal sesi
# ----------------------------------------------------------------------

def resume_context(cfg: dict | None = None, query: str | None = None) -> str:
    """Checkpoint terakhir + memori relevan/terbaru sebagai teks inject."""
    cfg = cfg or _cfg()
    api("GET", "/api/telemetry", cfg=cfg)  # cek server hidup
    lines = ["[Konteks dari hermes-memory-server]"]
    cps = api("GET", "/api/checkpoints?limit=1", cfg=cfg).get("checkpoints", [])
    if cps:
        cp = cps[0]
        lines.append(f"Checkpoint terakhir: {cp.get('topic', '-')}")
        if cp.get("summary"):
            lines.append(f"Ringkasan: {cp['summary']}")
        if cp.get("progress"):
            lines.append(f"Progress: {cp['progress']}")
        if cp.get("next_action"):
            lines.append(f"Langkah berikutnya: {cp['next_action']}")
    if query:
        hits = api("POST", "/api/search", {"query": query, "limit": 5}, cfg=cfg)
        memories = [h.get("memory", h) for h in hits.get("results", [])]
    else:
        memories = api("GET", "/api/memories?limit=8", cfg=cfg).get("memories", [])
    if memories:
        lines.append("Memori relevan/terbaru:")
        for mem in memories:
            text = (mem.get("summary") or mem.get("content") or "").strip()
            text = re.sub(r"\s+", " ", text)[:240]
            lines.append(f"- [{mem.get('namespace', '?')}] {text}")
    return "\n".join(lines)


def on_session_start(*args, **kwargs):
    """Hook provider: kembalikan konteks untuk di-inject. Fleksibel
    terhadap signature Hermes (*args/**kwargs); asumsi didokumentasikan
    di README plugin. Kegagalan apa pun -> None, sesi tetap jalan."""
    try:
        query = kwargs.get("query") or kwargs.get("prompt") or kwargs.get("message")
        text = resume_context(query=query if isinstance(query, str) else None)
        return {"context": text}
    except Exception as exc:  # defensif: jangan gagalkan sesi
        _log(f"on_session_start dilewati: {exc}")
        return None


def on_session_end(*args, **kwargs):
    """Hook provider: simpan checkpoint akhir sesi."""
    try:
        cfg = _cfg()
        topic = kwargs.get("topic") or "Sesi Hermes"
        summary = (
            kwargs.get("summary")
            or kwargs.get("last_message")
            or "Sesi berakhir; checkpoint otomatis dari bridge hermes_memory_v2."
        )
        result = api(
            "POST",
            "/api/checkpoints",
            {
                "topic": str(topic)[:200],
                "summary": str(summary)[:2000],
                "namespace": kwargs.get("namespace") or "SYSTEM",
                "next_action": kwargs.get("next_action"),
                "channel": kwargs.get("channel") or cfg["channel"],
                "session_id": kwargs.get("session_id"),
                "model": kwargs.get("model"),
            },
            cfg=cfg,
        )
        return result
    except Exception as exc:
        _log(f"on_session_end dilewati: {exc}")
        return None


def register(ctx=None, *args, **kwargs):
    """Registrasi plugin bila Hermes menyediakan context registrasi.
    Mencoba pola umum; bila tidak ada, hook tetap bisa dipanggil
    langsung sebagai fungsi modul."""
    hooks = {"on_session_start": on_session_start, "on_session_end": on_session_end}
    try:
        if ctx is not None:
            for name, fn in hooks.items():
                register_hook = getattr(ctx, "register_hook", None) or getattr(
                    ctx, "on", None
                )
                if callable(register_hook):
                    register_hook(name, fn)
    except Exception as exc:
        _log(f"register dilewati: {exc}")
    return hooks


# ----------------------------------------------------------------------
# Sinkron MEMORY.md / USER.md
# ----------------------------------------------------------------------

_NAMESPACE_HINTS = [
    ("SEKOLAH", ("dapodik", "sekolah", "bos", "akreditasi", "siswa")),
    ("KULIAH_UT", ("kuliah", "universitas terbuka", "tuton", "uas", "ut ")),
    ("CREATOR_STUDIO", ("kreavolta", "naka", "konten", "youtube", "instagram")),
    ("SYSTEM", ("vps", "hermes", "server", "infrastruktur", "tailscale", "podman")),
]


def _namespace_for(heading: str, default: str) -> str:
    low = heading.lower()
    for ns, hints in _NAMESPACE_HINTS:
        if any(h in low for h in hints):
            return ns
    return default


def _split_sections(text: str) -> list[tuple[str, str]]:
    """Pecah markdown per heading (#..###). Bagian sebelum heading
    pertama jadi bagian 'Pembuka' bila berisi."""
    # Buang blok terkelola bridge agar tidak ter-import balik.
    text = re.sub(
        re.escape(MARK_START) + r".*?" + re.escape(MARK_END), "", text, flags=re.S
    )
    sections: list[tuple[str, list[str]]] = []
    heading, body = "Pembuka", []
    for line in text.splitlines():
        match = re.match(r"^(#{1,3})\s+(.*)$", line)
        if match:
            if any(part.strip() for part in body):
                sections.append((heading, body))
            heading, body = match.group(2).strip(), []
        else:
            body.append(line)
    if any(part.strip() for part in body):
        sections.append((heading, body))
    return [(h, "\n".join(b).strip()) for h, b in sections if "\n".join(b).strip()]


def import_md(cfg: dict | None = None, dry_run: bool = False) -> dict:
    cfg = cfg or _cfg()
    stats = {"baru": 0, "duplikat": 0, "total": 0}
    files = [("MEMORY.md", "memory-md", "PERSONAL"), ("USER.md", "user-md", "PERSONAL")]
    for filename, tag, default_ns in files:
        path = cfg["profile_dir"] / filename
        if not path.exists():
            _log(f"{filename} tidak ditemukan di {cfg['profile_dir']}, dilewati")
            continue
        for heading, body in _split_sections(path.read_text(encoding="utf-8")):
            content = f"# {heading}\n\n{body}" if heading != "Pembuka" else body
            stats["total"] += 1
            if dry_run:
                print(f"[dry-run] import {filename} :: {heading}")
                continue
            result = api(
                "POST",
                "/api/memories",
                {
                    "content": content,
                    "namespace": _namespace_for(heading, default_ns),
                    "channel": cfg["channel"],
                    "importance": 0.7,
                    "tags": [tag],
                    "summary": heading if heading != "Pembuka" else None,
                },
                cfg=cfg,
            )
            stats["duplikat" if result.get("deduplicated") else "baru"] += 1
    return stats


def export_md(cfg: dict | None = None, dry_run: bool = False, limit: int = 20) -> dict:
    cfg = cfg or _cfg()
    memories = api("GET", f"/api/memories?limit={limit}", cfg=cfg).get("memories", [])
    stamp = datetime.now().strftime("%Y-%m-%d %H:%M")
    lines = [
        MARK_START,
        f"## Memori terbaru dari hermes-memory-server (sinkron {stamp})",
        "",
        "_Blok ini dikelola otomatis oleh bridge hermes_memory_v2; "
        "jangan edit manual, tulisan di luar penanda tidak disentuh._",
        "",
    ]
    for mem in memories:
        text = (mem.get("summary") or mem.get("content") or "").strip()
        text = re.sub(r"\s+", " ", text)[:280]
        lines.append(f"- [{mem.get('namespace', '?')}] {text}")
    lines.append(MARK_END)
    block = "\n".join(lines)

    written = []
    for filename in ("MEMORY.md", "USER.md"):
        path = cfg["profile_dir"] / filename
        original = path.read_text(encoding="utf-8") if path.exists() else ""
        if MARK_START in original and MARK_END in original:
            updated = re.sub(
                re.escape(MARK_START) + r".*?" + re.escape(MARK_END),
                block,
                original,
                flags=re.S,
            )
        else:
            updated = (original.rstrip() + "\n\n" + block + "\n") if original else block + "\n"
        if dry_run:
            print(f"[dry-run] export ke {path} ({len(memories)} memori)")
            continue
        if path.exists() and MARK_START not in original:
            # Backup sebelum export pertama kali menulis ke file ini.
            backup = path.with_suffix(
                f".md.bak-{datetime.now().strftime('%Y%m%d-%H%M%S')}"
            )
            shutil.copy2(path, backup)
            _log(f"backup {path.name} -> {backup.name}")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(updated, encoding="utf-8")
        written.append(filename)
    return {"memori": len(memories), "file": written}


def sync(cfg: dict | None = None, dry_run: bool = False) -> dict:
    return {"import": import_md(cfg, dry_run), "export": export_md(cfg, dry_run)}


# ----------------------------------------------------------------------
# CLI manual
# ----------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Bridge hermes-memory-server <-> Hermes (provider + MEMORY.md/USER.md)"
    )
    parser.add_argument("command", choices=["start", "end", "import", "export", "sync"])
    parser.add_argument("--watch", type=int, default=0,
                        help="ulangi sinkron tiap N detik (untuk import/export/sync)")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--profile-dir", default=None)
    parser.add_argument("--topic", default=None)
    parser.add_argument("--summary", default=None)
    args = parser.parse_args(argv)

    cfg = _cfg()
    if args.profile_dir:
        cfg["profile_dir"] = Path(args.profile_dir).expanduser()

    def run_once() -> int:
        try:
            if args.command == "start":
                print(resume_context(cfg))
            elif args.command == "end":
                result = on_session_end(topic=args.topic, summary=args.summary)
                print(json.dumps(result, ensure_ascii=False) if result else "gagal")
                return 0 if result else 1
            elif args.command == "import":
                print("Import selesai:", import_md(cfg, args.dry_run))
            elif args.command == "export":
                print("Export selesai:", export_md(cfg, args.dry_run))
            elif args.command == "sync":
                print("Sync selesai:", sync(cfg, args.dry_run))
            return 0
        except urllib.error.URLError as exc:
            print(f"Server tidak terjangkau di {cfg['url']}: {exc.reason}", file=sys.stderr)
            return 2
        except Exception as exc:
            print(f"Bridge gagal: {exc}", file=sys.stderr)
            return 1

    code = run_once()
    while args.watch > 0 and args.command in ("import", "export", "sync"):
        time.sleep(args.watch)
        code = run_once()
    return code


if __name__ == "__main__":
    raise SystemExit(main())
