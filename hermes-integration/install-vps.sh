#!/usr/bin/env bash
# install-vps.sh — pasang hermes-memory-server di VPS (Podman + Tailscale).
#
# Idempoten dan aman: tidak menimpa .env/config/DB yang sudah ada.
# Jalankan dari root repo:  bash hermes-integration/install-vps.sh
# Variabel opsional:
#   HERMES_HOME   folder Hermes Agent (default ~/.hermes)
#   TAILSCALE_IP  IP bind; default dideteksi dari `tailscale ip -4`
set -euo pipefail

cd "$(dirname "$0")/.."   # root repo
HERMES_HOME="${HERMES_HOME:-$HOME/.hermes}"
COMPOSE_FILE="hermes-integration/podman-compose.yml"
ENV_FILE="hermes-integration/.env"

echo "== hermes-memory-server: install VPS =="

command -v podman >/dev/null || { echo "ERROR: podman tidak ditemukan. Pasang dulu: sudo apt install podman"; exit 1; }

# 1. IP Tailscale untuk bind (dashboard+MCP hanya di tailnet).
if [ -z "${TAILSCALE_IP:-}" ]; then
  TAILSCALE_IP="$(tailscale ip -4 2>/dev/null | head -1 || true)"
fi
if [ -z "${TAILSCALE_IP:-}" ]; then
  echo "PERINGATAN: IP Tailscale tidak terdeteksi; bind ke 127.0.0.1."
  echo "  Dashboard hanya bisa diakses lokal/SSH tunnel sampai Tailscale aktif."
  TAILSCALE_IP="127.0.0.1"
fi
echo "Bind IP: $TAILSCALE_IP:8765"

# 2. Token auth: buat sekali, jangan timpa yang sudah ada.
if [ -f "$ENV_FILE" ]; then
  echo ".env sudah ada — dipertahankan (token tidak diubah)."
else
  TOKEN="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  umask 077
  printf 'HERMES_MEMORY_TOKEN=%s\n' "$TOKEN" > "$ENV_FILE"
  echo ".env dibuat dengan token acak baru (chmod 600)."
  echo "  Token yang sama harus dipakai Hermes + dashboard."
fi
chmod 600 "$ENV_FILE" || true

# 3. Sesuaikan IP bind di compose (hanya placeholder yang diganti).
if grep -q '100\.x\.y\.z' "$COMPOSE_FILE"; then
  sed -i "s/100\.x\.y\.z/$TAILSCALE_IP/g" "$COMPOSE_FILE"
  echo "podman-compose.yml: placeholder IP diganti $TAILSCALE_IP."
fi

# 4. Build + jalankan container.
echo "Build image (frontend + Rust, beberapa menit pertama kali)..."
podman compose -f "$COMPOSE_FILE" --env-file "$ENV_FILE" up -d --build

# 5. Pasang skill ke Hermes Agent (tidak menimpa modifikasi lokal
#    tanpa cadangan).
SKILL_SRC="hermes-integration/skills/enterprise-memory"
SKILL_DST="$HERMES_HOME/skills/enterprise-memory"
mkdir -p "$SKILL_DST"
if [ -f "$SKILL_DST/SKILL.md" ] && ! cmp -s "$SKILL_SRC/SKILL.md" "$SKILL_DST/SKILL.md"; then
  cp "$SKILL_DST/SKILL.md" "$SKILL_DST/SKILL.md.bak-$(date +%Y%m%d%H%M%S)"
  echo "Skill lama dicadangkan sebelum diperbarui."
fi
cp "$SKILL_SRC/SKILL.md" "$SKILL_DST/SKILL.md"
echo "Skill enterprise-memory terpasang di $SKILL_DST"

# 6. Verifikasi.
echo
echo "== Verifikasi =="
sleep 2
# shellcheck disable=SC1091
TOKEN="$(grep '^HERMES_MEMORY_TOKEN=' "$ENV_FILE" | cut -d= -f2-)"
if curl -fsS -H "Authorization: Bearer $TOKEN" "http://$TAILSCALE_IP:8765/health"; then
  echo
  echo "OK: /health menjawab."
else
  echo "GAGAL: /health tidak menjawab. Cek: podman logs hermes-memory"
  exit 1
fi
cat <<NEXT

Langkah berikutnya:
  1. Dashboard : http://$TAILSCALE_IP:8765  (masukkan token dari $ENV_FILE)
  2. Hermes MCP: salin hermes-integration/hermes-config-snippet.yaml
     ke konfigurasi Hermes, sesuaikan IP + token.
  3. Restart Hermes Agent agar skill enterprise-memory terbaca.
  4. Uji: minta Hermes mengingat satu fakta dari Telegram, lalu
     tanyakan kembali dari CLI — dashboard akan menyala (pulse).
NEXT
