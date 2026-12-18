#!/usr/bin/env bash
# FrameLink Server — Universal Ubuntu Installer
# Usage:
#   ./install_server.sh [--video /dev/video0] [--audio hw:1,0] [--port 8090] [--dir ~/framelink]
set -euo pipefail

REPO_URL="${FRAMELINK_REPO:-https://github.com/Flaxa-Technologies/framelink.git}"
INSTALL_DIR="${HOME}/framelink"
VIDEO_DEV="/dev/video0"
AUDIO_DEV=""
PORT="8090"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --video) VIDEO_DEV="$2"; shift 2 ;;
    --audio) AUDIO_DEV="$2"; shift 2 ;;
    --port)  PORT="$2"; shift 2 ;;
    --dir)   INSTALL_DIR="$2"; shift 2 ;;
    *) shift ;;
  esac
done

echo "[FrameLink] Installing system dependencies..."
export DEBIAN_FRONTEND=noninteractive
sudo -n apt-get update -qq || sudo apt-get update -qq
sudo -n apt-get install -y -qq ffmpeg v4l-utils alsa-utils python3 python3-venv python3-pip git vainfo i965-va-driver intel-media-va-driver 2>/dev/null || \
  sudo apt-get install -y -qq ffmpeg v4l-utils alsa-utils python3 python3-venv python3-pip git

echo "[FrameLink] Ensuring video/audio/render group membership for ${USER}..."
sudo usermod -aG video,audio,render "${USER}" 2>/dev/null || true

if [[ -d "${INSTALL_DIR}/.git" ]]; then
  echo "[FrameLink] Updating existing installation in ${INSTALL_DIR}..."
  git -C "${INSTALL_DIR}" fetch --depth=1 origin main || true
  git -C "${INSTALL_DIR}" reset --hard origin/main || true
else
  echo "[FrameLink] Cloning FrameLink into ${INSTALL_DIR}..."
  git clone --depth=1 "${REPO_URL}" "${INSTALL_DIR}"
fi

echo "[FrameLink] Setting up Python virtual environment..."
python3 -m venv "${INSTALL_DIR}/.venv"
"${INSTALL_DIR}/.venv/bin/pip" install --upgrade pip -q
"${INSTALL_DIR}/.venv/bin/pip" install -r "${INSTALL_DIR}/requirements.txt" -q

echo "[FrameLink] Writing capture configuration (${VIDEO_DEV} / ${AUDIO_DEV:-auto})..."
mkdir -p "${INSTALL_DIR}/config" "${INSTALL_DIR}/recordings" "${INSTALL_DIR}/assets" "${INSTALL_DIR}/logs"
"${INSTALL_DIR}/.venv/bin/python" - << PYEOF
import json, sys
from pathlib import Path
sys.path.insert(0, "${INSTALL_DIR}")
from backend.config import load_config, save_config
cfg = load_config()
cfg["capture"]["video_device"] = "${VIDEO_DEV}"
if "${AUDIO_DEV}":
    cfg["capture"]["audio_device"] = "${AUDIO_DEV}"
save_config(cfg)
print("Saved FrameLink config for", cfg["capture"]["video_device"], cfg["capture"]["audio_device"])
PYEOF

echo "[FrameLink] Installing & enabling systemd service (port ${PORT})..."
SERVICE_FILE="/etc/systemd/system/framelink.service"
sudo tee "${SERVICE_FILE}" >/dev/null << SVCEOF
[Unit]
Description=FrameLink - Headless Dual-PC Streaming & Capture Server
After=network-online.target sound.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=simple
User=${USER}
Group=${USER}
SupplementaryGroups=video audio render
WorkingDirectory=${INSTALL_DIR}
Environment=LIBVA_DRIVER_NAME=i965
Environment=STREAM_STUDIO_HOST=0.0.0.0
Environment=STREAM_STUDIO_PORT=${PORT}
Environment=PYTHONUNBUFFERED=1
ExecStart=${INSTALL_DIR}/.venv/bin/uvicorn backend.app:app --host 0.0.0.0 --port ${PORT} --log-level info
Restart=always
RestartSec=3
TimeoutStopSec=15
KillSignal=SIGTERM

[Install]
WantedBy=multi-user.target
SVCEOF

sudo systemctl daemon-reload
sudo systemctl enable --now framelink.service
sleep 2

LAN_IP="$(hostname -I | awk '{print $1}')"
echo "FRAMELINK_READY_IP=${LAN_IP}:${PORT}"
echo "[FrameLink] Installed and running at http://${LAN_IP}:${PORT}"
