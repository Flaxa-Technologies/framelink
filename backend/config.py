from __future__ import annotations

import json
import os
import stat
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken

BASE_DIR = Path(__file__).resolve().parent.parent
CONFIG_DIR = BASE_DIR / "config"
RECORDINGS_DIR = BASE_DIR / "recordings"
ASSETS_DIR = BASE_DIR / "assets"
LOGS_DIR = BASE_DIR / "logs"

CONFIG_FILE = CONFIG_DIR / "studio_config.json"
SECRET_KEY_FILE = CONFIG_DIR / ".secret.key"

DEFAULT_PORT = int(os.environ.get("STREAM_STUDIO_PORT", "8090"))
DEFAULT_HOST = os.environ.get("STREAM_STUDIO_HOST", "0.0.0.0")


def ensure_dirs() -> None:
    for d in (CONFIG_DIR, RECORDINGS_DIR, ASSETS_DIR, LOGS_DIR):
        d.mkdir(parents=True, exist_ok=True)


def _get_fernet() -> Fernet:
    ensure_dirs()
    if not SECRET_KEY_FILE.exists():
        key = Fernet.generate_key()
        SECRET_KEY_FILE.write_bytes(key)
        os.chmod(SECRET_KEY_FILE, stat.S_IRUSR | stat.S_IWUSR)
    else:
        key = SECRET_KEY_FILE.read_bytes().strip()
    return Fernet(key)


def encrypt_secret(plaintext: str) -> str:
    if not plaintext:
        return ""
    f = _get_fernet()
    return "enc:" + f.encrypt(plaintext.encode("utf-8")).decode("ascii")


def decrypt_secret(ciphertext: str) -> str:
    if not ciphertext:
        return ""
    if not ciphertext.startswith("enc:"):
        return ciphertext
    f = _get_fernet()
    try:
        return f.decrypt(ciphertext[4:].encode("ascii")).decode("utf-8")
    except InvalidToken:
        return ""


def mask_secret(secret: str) -> str:
    if not secret:
        return ""
    if len(secret) <= 6:
        return "*" * len(secret)
    return secret[:3] + "*" * (len(secret) - 6) + secret[-3:]


def default_config() -> dict[str, Any]:
    return {
        "capture": {
            "video_device": "/dev/video0",
            "audio_device": "hw:1,0",
            "input_format": "mjpeg",
            "width": 1920,
            "height": 1080,
            "fps": 60,
            "audio_sample_rate": 48000,
            "audio_channels": 2,
            "auto_start": True,
        },
        "video_color": {
            "enabled": False,
            "brightness": 0.0,
            "contrast": 1.0,
            "saturation": 1.0,
            "gamma": 1.0,
            "hue": 0.0,
            "sharpness": 0.0,
        },
        "video_color_presets": [],
        "active_color_preset_id": "",
        "audio": {
            "master_volume": 1.0,
            "master_muted": False,
            "mic_enabled": False,
            "mic_device": "",
            "mic_volume": 1.0,
            "mic_muted": False,
            "desktop_bridge_enabled": False,
            "desktop_volume": 1.0,
            "desktop_muted": False,
            "discord_enabled": True,
            "discord_volume": 1.0,
            "discord_muted": False,
            "sync_offset_ms": 0,
        },
        "recording": {
            "mode": "x264",  # "x264" (sharp real-time H.264), "vaapi" (low-CPU GPU), or "passthrough" (raw MJPEG)
            "container": "mkv",
            "x264_preset": "superfast",
            "x264_crf": 21,
            "x264_fps": 0,  # 0 = match capture/portrait FPS
            "vaapi_rc_mode": "VBR",
            "vaapi_qp": 22,
            "vaapi_fps": 0,  # 0 = match capture/portrait FPS
            "vaapi_bitrate_kbps": 8000,
            "audio_bitrate_kbps": 160,
            "auto_compress_raw": False,
            "storage_warn_gb": 5.0,
            "storage_crit_gb": 2.0,
            "filename_prefix": "capture",
            "directory": str(RECORDINGS_DIR),
        },
        "streaming": {
            "landscape": {
                "platform": "youtube",
                "rtmp_url": "rtmp://a.rtmp.youtube.com/live2",
                "stream_key_enc": "",
                "width": 1920,
                "height": 1080,
                "fps": 30,
                "video_bitrate_kbps": 6000,
                "audio_bitrate_kbps": 160,
                "encoder": "h264_vaapi",
            },
            "portrait": {
                "platform": "youtube",
                "rtmp_url": "rtmp://a.rtmp.youtube.com/live2",
                "stream_key_enc": "",
                "width": 1080,
                "height": 1920,
                "fps": 30,
                "video_bitrate_kbps": 4500,
                "audio_bitrate_kbps": 160,
                "encoder": "h264_vaapi",
            },
        },
        "active_landscape_scene_id": "scene-gameplay",
        "active_portrait_scene_id": "vscene-gameplay",
        "transition": {
            "type": "cut",
            "duration_ms": 300,
        },
        "scenes": [
            {
                "id": "scene-gameplay",
                "name": "Main HDMI Capture",
                "preset": "1080p60 Raw Capture",
                "canvas_width": 1920,
                "canvas_height": 1080,
                "background_color": "#090b0f",
                "sources": [
                    {
                        "id": "src-hdmi-main",
                        "type": "hdmi",
                        "name": "HDMI Capture",
                        "enabled": True,
                        "device": "/dev/video0",
                        "x": 0,
                        "y": 0,
                        "width": 1920,
                        "height": 1080,
                        "opacity": 1.0,
                        "z_index": 0,
                    }
                ],
            },
            {
                "id": "scene-stream-hud",
                "name": "Gameplay + Overlay",
                "preset": "Stream HUD",
                "canvas_width": 1920,
                "canvas_height": 1080,
                "background_color": "#090b0f",
                "sources": [
                    {
                        "id": "src-hdmi-hud",
                        "type": "hdmi",
                        "name": "HDMI Capture",
                        "enabled": True,
                        "device": "/dev/video0",
                        "x": 0,
                        "y": 0,
                        "width": 1920,
                        "height": 1080,
                        "opacity": 1.0,
                        "z_index": 0,
                    },
                    {
                        "id": "src-text-live",
                        "type": "text",
                        "name": "Stream Banner",
                        "enabled": True,
                        "text": "LIVE | 1080p60",
                        "font_size": 28,
                        "color": "#f8fafc",
                        "bg_color": "#0f172acc",
                        "x": 36,
                        "y": 32,
                        "width": 320,
                        "height": 48,
                        "opacity": 1.0,
                        "z_index": 10,
                    },
                ],
            },
        ],
        "portrait_scenes": [
            {
                "id": "vscene-gameplay",
                "name": "Vertical Center Crop",
                "preset": "9:16 Gameplay Focus",
                "canvas_width": 1080,
                "canvas_height": 1920,
                "background_color": "#090b0f",
                "sources": [
                    {
                        "id": "vsrc-hdmi-main",
                        "type": "hdmi",
                        "name": "HDMI Gameplay",
                        "enabled": True,
                        "device": "/dev/video0",
                        "crop_x": 420,
                        "crop_y": 0,
                        "crop_w": 1080,
                        "crop_h": 1080,
                        "x": 0,
                        "y": 420,
                        "width": 1080,
                        "height": 1080,
                        "opacity": 1.0,
                        "z_index": 0,
                    },
                    {
                        "id": "vsrc-title",
                        "type": "text",
                        "name": "Vertical Header",
                        "enabled": True,
                        "text": "VERTICAL STREAM",
                        "font_size": 42,
                        "color": "#f8fafc",
                        "bg_color": "#090b0faa",
                        "x": 120,
                        "y": 140,
                        "width": 840,
                        "height": 72,
                        "opacity": 1.0,
                        "z_index": 10,
                    },
                ],
            },
            {
                "id": "vscene-fullwidth",
                "name": "Letterboxed 16:9 + Cam",
                "preset": "9:16 Full Gameplay",
                "canvas_width": 1080,
                "canvas_height": 1920,
                "background_color": "#0b0f17",
                "sources": [
                    {
                        "id": "vsrc-hdmi-fit",
                        "type": "hdmi",
                        "name": "HDMI 16:9 Fit",
                        "enabled": True,
                        "device": "/dev/video0",
                        "crop_x": 0,
                        "crop_y": 0,
                        "crop_w": 1920,
                        "crop_h": 1080,
                        "x": 0,
                        "y": 656,
                        "width": 1080,
                        "height": 608,
                        "opacity": 1.0,
                        "z_index": 0,
                    }
                ],
            },
        ],
    }


def _deep_merge(base: dict[str, Any], override: dict[str, Any]) -> dict[str, Any]:
    merged = dict(base)
    for k, v in override.items():
        if isinstance(v, dict) and isinstance(merged.get(k), dict):
            merged[k] = _deep_merge(merged[k], v)
        else:
            merged[k] = v
    return merged


def load_config() -> dict[str, Any]:
    ensure_dirs()
    defaults = default_config()
    if not CONFIG_FILE.exists():
        save_config(defaults)
        return defaults
    try:
        raw = json.loads(CONFIG_FILE.read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            return defaults
        return _deep_merge(defaults, raw)
    except (json.JSONDecodeError, OSError):
        return defaults


def save_config(cfg: dict[str, Any]) -> None:
    ensure_dirs()
    tmp = CONFIG_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps(cfg, indent=2), encoding="utf-8")
    tmp.replace(CONFIG_FILE)
