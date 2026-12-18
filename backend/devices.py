from __future__ import annotations

import re
import subprocess
from pathlib import Path
from typing import Any


def _run(cmd: list[str], timeout: float = 5.0) -> tuple[int, str]:
    try:
        proc = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=timeout,
            check=False,
        )
        return proc.returncode, proc.stdout
    except (OSError, subprocess.TimeoutExpired) as exc:
        return 1, str(exc)


def discover_v4l2_devices() -> list[dict[str, Any]]:
    rc, out = _run(["v4l2-ctl", "--list-devices"])
    if rc != 0:
        return []

    devices: list[dict[str, Any]] = []
    current_name = ""
    current_paths: list[str] = []

    def flush() -> None:
        if current_name and current_paths:
            for dev_path in current_paths:
                if not dev_path.startswith("/dev/video"):
                    continue
                formats = _inspect_v4l2_formats(dev_path)
                if not formats:
                    continue
                devices.append(
                    {
                        "name": current_name,
                        "device": dev_path,
                        "formats": formats,
                    }
                )

    for line in out.splitlines():
        if not line.strip():
            flush()
            current_name = ""
            current_paths = []
            continue
        if not line.startswith("\t") and not line.startswith(" "):
            flush()
            current_name = line.rstrip(":").strip()
            current_paths = []
        else:
            current_paths.append(line.strip())
    flush()
    return devices


def _inspect_v4l2_formats(device: str) -> list[dict[str, Any]]:
    rc, out = _run(["v4l2-ctl", "-d", device, "--list-formats-ext"])
    if rc != 0:
        return []

    formats: list[dict[str, Any]] = []
    cur_fmt: dict[str, Any] | None = None
    cur_size: dict[str, Any] | None = None

    for line in out.splitlines():
        m_fmt = re.search(r"\[\d+\]:\s+'([^']+)'\s+\(([^)]+)\)", line)
        if m_fmt:
            cur_fmt = {
                "pixel_format": m_fmt.group(1),
                "description": m_fmt.group(2),
                "sizes": [],
            }
            formats.append(cur_fmt)
            cur_size = None
            continue

        m_size = re.search(r"Size:\s+Discrete\s+(\d+)x(\d+)", line)
        if m_size and cur_fmt is not None:
            cur_size = {
                "width": int(m_size.group(1)),
                "height": int(m_size.group(2)),
                "fps": [],
            }
            cur_fmt["sizes"].append(cur_size)
            continue

        m_fps = re.search(r"\(([\d.]+)\s+fps\)", line)
        if m_fps and cur_size is not None:
            fps_val = float(m_fps.group(1))
            fps_int = int(round(fps_val))
            if fps_int not in cur_size["fps"]:
                cur_size["fps"].append(fps_int)

    return formats


def discover_alsa_devices() -> list[dict[str, Any]]:
    rc, out = _run(["arecord", "-l"])
    if rc != 0:
        return []

    devices: list[dict[str, Any]] = []
    for line in out.splitlines():
        m = re.match(
            r"card\s+(\d+):\s+([^\[]+)\[([^\]]+)\],\s+device\s+(\d+):\s+([^\[]+)\[([^\]]+)\]",
            line.strip(),
        )
        if m:
            card = int(m.group(1))
            dev = int(m.group(4))
            devices.append(
                {
                    "id": f"hw:{card},{dev}",
                    "plughw": f"plughw:{card},{dev}",
                    "card": card,
                    "device": dev,
                    "card_name": m.group(3).strip(),
                    "device_name": m.group(6).strip(),
                    "label": f"{m.group(3).strip()} ({m.group(6).strip()}) [hw:{card},{dev}]",
                }
            )
    return devices


def discover_vaapi() -> dict[str, Any]:
    render_node = "/dev/dri/renderD128"
    available = Path(render_node).exists()
    driver = "i965"
    profiles: list[str] = []
    if available:
        rc, out = _run(["vainfo", "--display", "drm", "--device", render_node])
        if rc == 0:
            for line in out.splitlines():
                if "Driver version:" in line:
                    driver = line.split("Driver version:", 1)[1].strip()
                if "VAProfile" in line and "VAEntrypointEncSlice" in line:
                    profiles.append(line.strip())
    return {
        "available": available,
        "render_node": render_node,
        "driver": driver,
        "h264_encode": any("VAProfileH264" in p for p in profiles),
        "profiles": profiles,
    }


def discover_all_devices() -> dict[str, Any]:
    return {
        "video": discover_v4l2_devices(),
        "audio": discover_alsa_devices(),
        "vaapi": discover_vaapi(),
    }
