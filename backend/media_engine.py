from __future__ import annotations

import ctypes
import json
import logging
import os
import re
import shutil
import signal
import socket
import subprocess
import threading
import time
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path
from typing import Any

import psutil

from .audio_bridge import AudioStreamBridge
from .browser_renderer import BrowserOverlayRenderer
from .compositor import (
    _ffmpeg_color,
    build_scene_ffmpeg_inputs_and_filter,
    is_pure_passthrough_scene,
    scene_uses_cpu_overlay,
)
from .config import (
    CONFIG_DIR,
    LOGS_DIR,
    RECORDINGS_DIR,
    decrypt_secret,
    ensure_dirs,
    load_config,
    mask_secret,
    save_config,
)
from .devices import discover_all_devices
from .ebml_mux import MatroskaIngestHub, Subscriber
from .live_overlay import LiveOverlayBridge
from .stream_chat import LiveChatManager

logger = logging.getLogger("stream_studio.engine")


def _vaapi_env() -> dict[str, str]:
    env = os.environ.copy()
    env.setdefault("LIBVA_DRIVER_NAME", "i965")
    return env


def _redact(text: str, secrets: list[str]) -> str:
    res = text
    for sec in secrets:
        if sec and len(sec) >= 4:
            res = res.replace(sec, "***MASKED***")
    return res


def probe_media_file(path: Path, count_frames: bool = False) -> dict[str, Any]:
    if not path.exists():
        return {"error": "file not found"}
    cmd = [
        "ffprobe",
        "-v",
        "error",
        "-show_format",
        "-show_streams",
        "-of",
        "json",
    ]
    if count_frames:
        cmd.append("-count_frames")
    cmd.append(str(path))
    try:
        import json

        proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=15)
        if proc.returncode != 0:
            return {"error": proc.stderr.strip() or f"ffprobe exit {proc.returncode}"}
        data = json.loads(proc.stdout)
        fmt = data.get("format", {})
        streams = data.get("streams", [])
        video = next((s for s in streams if s.get("codec_type") == "video"), None)
        audio = next((s for s in streams if s.get("codec_type") == "audio"), None)
        return {
            "filename": path.name,
            "size_bytes": path.stat().st_size,
            "format_name": fmt.get("format_name"),
            "duration_sec": float(fmt.get("duration") or 0.0),
            "bit_rate": int(fmt.get("bit_rate") or 0),
            "start_time": float(fmt.get("start_time") or 0.0),
            "video": {
                "codec": video.get("codec_name"),
                "width": video.get("width"),
                "height": video.get("height"),
                "avg_frame_rate": video.get("avg_frame_rate"),
                "nb_read_frames": int(video.get("nb_read_frames") or 0),
                "start_time": float(video.get("start_time") or 0.0),
            }
            if video
            else None,
            "audio": {
                "codec": audio.get("codec_name"),
                "sample_rate": int(audio.get("sample_rate") or 0),
                "channels": int(audio.get("channels") or 0),
                "nb_read_frames": int(audio.get("nb_read_frames") or 0),
                "start_time": float(audio.get("start_time") or 0.0),
            }
            if audio
            else None,
        }
    except Exception as exc:
        return {"error": str(exc)}


_LIBZMQ_LOCK = threading.Lock()
_LIBZMQ: Any = None
_LIBZMQ_TRIED = False


def _get_libzmq() -> Any:
    global _LIBZMQ, _LIBZMQ_TRIED
    with _LIBZMQ_LOCK:
        if _LIBZMQ_TRIED:
            return _LIBZMQ
        _LIBZMQ_TRIED = True
        for name in ("libzmq.so.5", "libzmq.so"):
            try:
                lib = ctypes.CDLL(name)
                lib.zmq_ctx_new.restype = ctypes.c_void_p
                lib.zmq_socket.argtypes = [ctypes.c_void_p, ctypes.c_int]
                lib.zmq_socket.restype = ctypes.c_void_p
                lib.zmq_setsockopt.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, ctypes.c_size_t]
                lib.zmq_connect.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
                lib.zmq_send.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int]
                lib.zmq_recv.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int]
                lib.zmq_close.argtypes = [ctypes.c_void_p]
                lib.zmq_ctx_term.argtypes = [ctypes.c_void_p]
                _LIBZMQ = lib
                break
            except OSError:
                continue
        return _LIBZMQ


def _pick_free_local_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _send_ffmpeg_zmq_commands(port: int, commands: list[str]) -> bool:
    if port <= 0 or not commands:
        return False
    lib = _get_libzmq()
    if lib is None:
        return False
    ctx = lib.zmq_ctx_new()
    if not ctx:
        return False
    sock = lib.zmq_socket(ctx, 3)  # ZMQ_REQ = 3
    if not sock:
        lib.zmq_ctx_term(ctx)
        return False
    try:
        linger = ctypes.c_int(0)
        timeout = ctypes.c_int(500)
        lib.zmq_setsockopt(sock, 17, ctypes.byref(linger), ctypes.sizeof(linger))
        lib.zmq_setsockopt(sock, 27, ctypes.byref(timeout), ctypes.sizeof(timeout))
        lib.zmq_setsockopt(sock, 28, ctypes.byref(timeout), ctypes.sizeof(timeout))
        if lib.zmq_connect(sock, f"tcp://127.0.0.1:{port}".encode("ascii")) != 0:
            return False
        buf = ctypes.create_string_buffer(256)
        ok = True
        for cmd in commands:
            raw = cmd.encode("utf-8")
            if lib.zmq_send(sock, raw, len(raw), 0) < 0:
                ok = False
                break
            n = lib.zmq_recv(sock, buf, 255, 0)
            if n <= 0:
                ok = False
                break
        return ok
    finally:
        lib.zmq_close(sock)
        lib.zmq_ctx_term(ctx)


class DiscordAudioRouter:
    """
    2-way 48 kHz stereo S16LE bridge between the local `framelink-discord` container
    (TCP 127.0.0.1:8096 speaker out, 127.0.0.1:8097 mic in), FrameLink's recording/streaming
    AudioStreamBridge, and connected Windows clients (WS /ws/discord-audio-out & /ws/discord-audio-in).
    """

    def __init__(self, mixer_bridge: AudioStreamBridge, spk_port: int = 8096, mic_port: int = 8097) -> None:
        self._mixer = mixer_bridge
        self._spk_port = spk_port
        self._mic_port = mic_port
        self._running = True
        self._sub_lock = threading.Lock()
        self._subscribers: list[tuple[Any, Any]] = []  # (asyncio.AbstractEventLoop, asyncio.Queue)
        self._mic_lock = threading.Lock()
        self._mic_sock: socket.socket | None = None
        self._mic_last_try = 0.0
        self.mic_connected = False
        self._spk_thread = threading.Thread(target=self._speaker_loop, daemon=True, name="discord-spk-rx")
        self._spk_thread.start()

    def subscribe_out(self, loop: Any, q: Any) -> None:
        with self._sub_lock:
            self._subscribers.append((loop, q))

    def unsubscribe_out(self, q: Any) -> None:
        with self._sub_lock:
            self._subscribers = [(lp, qq) for (lp, qq) in self._subscribers if qq is not q]

    def _speaker_loop(self) -> None:
        chunk_bytes = 3840  # 20 ms @ 48 kHz stereo s16le
        while self._running:
            sock: socket.socket | None = None
            try:
                sock = socket.create_connection(("127.0.0.1", self._spk_port), timeout=2.0)
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                sock.settimeout(3.0)
                buf = bytearray()
                while self._running:
                    data = sock.recv(4096)
                    if not data:
                        break
                    buf.extend(data)
                    while len(buf) >= chunk_bytes:
                        pkt = bytes(buf[:chunk_bytes])
                        del buf[:chunk_bytes]
                        self._mixer.push_pcm(pkt)
                        with self._sub_lock:
                            subs = list(self._subscribers)
                        for lp, qq in subs:
                            def _enq(q_ref=qq, p_ref=pkt):
                                if q_ref.full():
                                    try:
                                        q_ref.get_nowait()
                                    except Exception:
                                        pass
                                try:
                                    q_ref.put_nowait(p_ref)
                                except Exception:
                                    pass
                            try:
                                lp.call_soon_threadsafe(_enq)
                            except Exception:
                                pass
            except OSError:
                pass
            finally:
                self._mixer.set_connected(False)
                if sock is not None:
                    try:
                        sock.close()
                    except OSError:
                        pass
            if self._running:
                time.sleep(1.2)

    def push_mic_pcm(self, data: bytes) -> None:
        if not data or not self._running:
            return
        with self._mic_lock:
            if self._mic_sock is None:
                now = time.monotonic()
                if now - self._mic_last_try < 0.8:
                    return
                self._mic_last_try = now
                try:
                    s = socket.create_connection(("127.0.0.1", self._mic_port), timeout=0.5)
                    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    s.settimeout(0.5)
                    self._mic_sock = s
                    self.mic_connected = True
                except OSError:
                    self.mic_connected = False
                    return
            try:
                self._mic_sock.sendall(data)
                self.mic_connected = True
            except OSError:
                try:
                    self._mic_sock.close()
                except OSError:
                    pass
                self._mic_sock = None
                self.mic_connected = False

    def set_mic_disconnected(self) -> None:
        with self._mic_lock:
            self.mic_connected = False

    def stop(self) -> None:
        self._running = False
        with self._mic_lock:
            if self._mic_sock is not None:
                try:
                    self._mic_sock.close()
                except OSError:
                    pass
                self._mic_sock = None
            self.mic_connected = False


@dataclass
class OutputPipeline:
    name: str
    kind: str  # "recording" | "stream_landscape" | "stream_portrait"
    proc: subprocess.Popen | None = None
    subscriber: Subscriber | None = None
    feeder_thread: threading.Thread | None = None
    stderr_thread: threading.Thread | None = None
    active: bool = False
    started_at: float = 0.0
    output_path: str = ""
    mode: str = ""
    scene_id: str = ""
    fps: float = 0.0
    speed: float = 0.0
    bitrate_kbps: float = 0.0
    dropped_frames: int = 0
    total_frames: int = 0
    last_error: str = ""
    zmq_port: int = 0
    secrets: list[str] = field(default_factory=list)


class MediaEngine:
    def __init__(self) -> None:
        ensure_dirs()
        self.config: dict[str, Any] = load_config()
        self._lock = threading.RLock()

        # Capture ingest state
        self._refresh_lock = threading.Lock()
        self._capture_proc: subprocess.Popen | None = None
        self._capture_stderr_thread: threading.Thread | None = None
        self._hub: MatroskaIngestHub | None = None
        self._capture_wanted: bool = False
        self._capture_running: bool = False
        self._capture_started_at: float = 0.0
        self._capture_restarts: int = 0
        self._capture_last_error: str = ""
        self._recovery_timer: threading.Timer | None = None

        # Active output pipelines & recording pause state
        self._recording: OutputPipeline | None = None
        self._rec_paused: bool = False
        self._rec_parts: list[str] = []
        self._rec_final_path: str = ""
        self._rec_elapsed_before_pause: float = 0.0
        self._rec_mode: str = "passthrough"
        self._rec_orientation: str = "landscape"
        self._rec_scene_id: str = ""
        self._streams: dict[str, OutputPipeline] = {}

        # Remote Windows audio bridges (Mic, Desktop Loopback, & Server Discord Voice) + Browser Overlay Renderer
        self.mic_bridge = AudioStreamBridge("mic")
        self.desktop_bridge = AudioStreamBridge("desktop")
        self.discord_bridge = AudioStreamBridge("discord")
        self.discord_audio = DiscordAudioRouter(self.discord_bridge, spk_port=8096, mic_port=8097)
        self.browser_renderer = BrowserOverlayRenderer()

        # Live Stream Chat (YouTube / Twitch) & Streamer Tools
        self._markers_file = CONFIG_DIR / "stream_markers.json"
        self._stream_tools: dict[str, Any] = {
            "brb_active": False,
            "brb_text": "BE RIGHT BACK",
            "brb_mute_audio": True,
            "privacy_shield": False,
            "privacy_text": "SCREEN HIDDEN",
            "countdown_active": False,
            "countdown_end_epoch": 0.0,
            "countdown_label": "STREAM STARTING SOON",
            "countdown_fullscreen": True,
            "countdown_auto_hide": True,
            "banner_active": False,
            "banner_text": "",
            "chat_on_stream": False,
        }
        self._stream_markers: list[dict[str, Any]] = self._load_markers()
        self.chat = LiveChatManager(on_message=self._on_chat_update)

        # Dynamic live RGBA overlay feeds (landscape 16:9 + portrait 9:16) so hiding/adding/switching
        # overlays or scenes updates live broadcasts instantly without ending the stream
        self.overlay_landscape = LiveOverlayBridge(
            "landscape", 1920, 1080, lambda: self._get_overlay_render_state("landscape"), fps=4
        )
        self.overlay_portrait = LiveOverlayBridge(
            "portrait", 1080, 1920, lambda: self._get_overlay_render_state("portrait"), fps=4
        )
        self._sync_live_audio_controls()
        self.config_version: int = 0

        # Cached recording metadata (path -> (size, mtime_ns, codec, duration_sec))
        self._probe_cache: dict[str, tuple[int, int, str, float]] = {}

        # Offline libx264 post-recording compression manager (single job at a time)
        self._comp_lock = threading.Lock()
        self._comp_proc: subprocess.Popen | None = None
        self._comp_cancel_requested: bool = False
        self._comp_state: dict[str, Any] = {
            "active": False,
            "source_filename": "",
            "output_filename": "",
            "preset": "veryfast",
            "crf": 20,
            "progress_pct": 0.0,
            "speed": "",
            "eta_sec": 0.0,
            "source_size_bytes": 0,
            "output_size_bytes": 0,
            "error": "",
            "last_completed": None,
        }

        # Prime psutil cpu_percent
        psutil.cpu_percent(interval=None)

    # ------------------------------------------------------------------
    # Configuration & Devices
    # ------------------------------------------------------------------
    def get_devices(self) -> dict[str, Any]:
        return discover_all_devices()

    def get_public_config(self) -> dict[str, Any]:
        import copy

        cfg = copy.deepcopy(self.config)
        for target in ("landscape", "portrait"):
            st = cfg.get("streaming", {}).get(target, {})
            enc = st.pop("stream_key_enc", "")
            plain = decrypt_secret(enc)
            st["has_stream_key"] = bool(plain)
            st["stream_key_masked"] = mask_secret(plain)
        return cfg

    def update_config(self, patch: dict[str, Any]) -> dict[str, Any]:
        with self._lock:
            from .config import _deep_merge, encrypt_secret

            # Handle plaintext stream_key passed from UI safely
            streaming_patch = patch.get("streaming")
            if isinstance(streaming_patch, dict):
                for target in ("landscape", "portrait"):
                    tpatch = streaming_patch.get(target)
                    if isinstance(tpatch, dict) and "stream_key" in tpatch:
                        raw_key = str(tpatch.pop("stream_key") or "").strip()
                        if raw_key:
                            tpatch["stream_key_enc"] = encrypt_secret(raw_key)
                        elif raw_key == "":
                            tpatch["stream_key_enc"] = ""

            self.config = _deep_merge(self.config, patch)
            # Replace scene & color preset lists atomically when provided
            if "scenes" in patch and isinstance(patch["scenes"], list):
                self.config["scenes"] = patch["scenes"]
            if "portrait_scenes" in patch and isinstance(patch["portrait_scenes"], list):
                self.config["portrait_scenes"] = patch["portrait_scenes"]
            if "video_color_presets" in patch and isinstance(patch["video_color_presets"], list):
                self.config["video_color_presets"] = patch["video_color_presets"]
            save_config(self.config)
            self._sync_live_audio_controls()
            if "video_color" in patch:
                self._sync_live_video_color()
            self.overlay_landscape.mark_dirty()
            self.overlay_portrait.mark_dirty()
            self.config_version += 1
            return self.get_public_config()

    # ------------------------------------------------------------------
    # Live Overlay & Streamer Tools Helpers
    # ------------------------------------------------------------------
    def _on_chat_update(self) -> None:
        if self._stream_tools.get("chat_on_stream"):
            self.overlay_landscape.mark_dirty()
            self.overlay_portrait.mark_dirty()

    def _get_overlay_render_state(self, orientation: str) -> tuple[dict[str, Any], dict[str, Any], list[dict[str, Any]]]:
        with self._lock:
            scene = self.get_scene(orientation, None)
            tools = dict(self._stream_tools)
        msgs = self.chat.get_messages(limit=8) if tools.get("chat_on_stream") else []
        return scene, tools, msgs

    def _sync_live_audio_controls(self) -> None:
        with self._lock:
            aud = self.config.get("audio", {})
            brb_mute = bool(self._stream_tools.get("brb_active")) and bool(self._stream_tools.get("brb_mute_audio", True))
            hdmi_muted = bool(aud.get("master_muted", False)) or brb_mute
            hdmi_vol = float(aud.get("master_volume", 1.0))
            mic_muted = bool(aud.get("mic_muted", False)) or brb_mute
            mic_vol = float(aud.get("mic_volume", 1.0))
            desk_muted = bool(aud.get("desktop_muted", False)) or brb_mute
            desk_vol = float(aud.get("desktop_volume", 1.0))
            dc_muted = bool(aud.get("discord_muted", False)) or brb_mute
            dc_vol = float(aud.get("discord_volume", 1.0))
            if self._hub is not None:
                self._hub.audio_muted = hdmi_muted
                self._hub.audio_volume = hdmi_vol
            self.mic_bridge.muted = mic_muted
            self.mic_bridge.volume = mic_vol
            self.desktop_bridge.muted = desk_muted
            self.desktop_bridge.volume = desk_vol
            self.discord_bridge.muted = dc_muted
            self.discord_bridge.volume = dc_vol

    def _load_markers(self) -> list[dict[str, Any]]:
        try:
            if self._markers_file.exists():
                data = json.loads(self._markers_file.read_text(encoding="utf-8"))
                if isinstance(data, list):
                    return data[-100:]
        except Exception:
            pass
        return []

    def _save_markers(self) -> None:
        try:
            self._markers_file.write_text(json.dumps(self._stream_markers[-100:], indent=2), encoding="utf-8")
        except Exception:
            pass

    def get_stream_tools_state(self) -> dict[str, Any]:
        with self._lock:
            st = dict(self._stream_tools)
            if st.get("countdown_active"):
                rem = max(0.0, float(st.get("countdown_end_epoch", 0.0)) - time.time())
                if rem <= 0.0 and st.get("countdown_auto_hide", True):
                    self._stream_tools["countdown_active"] = False
                    st["countdown_active"] = False
                    self.overlay_landscape.mark_dirty()
                    self.overlay_portrait.mark_dirty()
                st["countdown_remaining_sec"] = int(round(rem))
            else:
                st["countdown_remaining_sec"] = 0
            st["markers"] = list(self._stream_markers[-30:])
            return st

    def update_stream_tools(self, patch: dict[str, Any]) -> dict[str, Any]:
        with self._lock:
            for k in (
                "brb_active",
                "brb_text",
                "brb_mute_audio",
                "privacy_shield",
                "privacy_text",
                "countdown_active",
                "countdown_label",
                "countdown_fullscreen",
                "countdown_auto_hide",
                "banner_active",
                "banner_text",
                "chat_on_stream",
            ):
                if k in patch:
                    self._stream_tools[k] = patch[k]
            if "countdown_seconds" in patch:
                secs = max(5, min(7200, int(patch["countdown_seconds"])))
                self._stream_tools["countdown_end_epoch"] = time.time() + secs
                self._stream_tools["countdown_active"] = True
        self._sync_live_audio_controls()
        self.overlay_landscape.mark_dirty()
        self.overlay_portrait.mark_dirty()
        return self.get_stream_tools_state()

    def add_stream_marker(self, label: str = "") -> dict[str, Any]:
        with self._lock:
            # Prefer active stream time, else recording time, else 0
            elapsed = 0.0
            source = "session"
            for tgt in ("landscape", "portrait"):
                st = self._streams.get(tgt)
                if st and st.active and st.proc and st.proc.poll() is None:
                    elapsed = max(0.0, time.monotonic() - st.started_at)
                    source = f"stream_{tgt}"
                    break
            else:
                rec = self._recording
                if rec and rec.active and rec.proc and rec.proc.poll() is None:
                    elapsed = self._rec_elapsed_before_pause + max(0.0, time.monotonic() - rec.started_at)
                    source = "recording"
            s = int(elapsed)
            ts_fmt = f"{s // 3600:02d}:{(s % 3600) // 60:02d}:{s % 60:02d}"
            marker = {
                "id": f"m_{int(time.time() * 1000)}",
                "time_str": ts_fmt,
                "elapsed_sec": round(elapsed, 1),
                "source": source,
                "label": label.strip() or "Highlight",
                "created_at": datetime.now().strftime("%H:%M:%S"),
            }
            self._stream_markers.append(marker)
            self._save_markers()
        return self.get_stream_tools_state()

    def clear_stream_markers(self) -> dict[str, Any]:
        with self._lock:
            self._stream_markers.clear()
            self._save_markers()
        return self.get_stream_tools_state()

    def get_scene(self, orientation: str = "landscape", scene_id: str | None = None) -> dict[str, Any]:
        if orientation == "portrait":
            scenes = self.config.get("portrait_scenes", [])
            target_id = scene_id or self.config.get("active_portrait_scene_id")
        else:
            scenes = self.config.get("scenes", [])
            target_id = scene_id or self.config.get("active_landscape_scene_id")

        for s in scenes:
            if s.get("id") == target_id:
                return s
        return scenes[0] if scenes else {
            "id": "fallback",
            "name": "Default",
            "canvas_width": 1080 if orientation == "portrait" else 1920,
            "canvas_height": 1920 if orientation == "portrait" else 1080,
            "sources": [],
        }

    # ------------------------------------------------------------------
    # Capture Ingest Lifecycle
    # ------------------------------------------------------------------
    def _auto_select_capture_devices(self, force_scan: bool = False) -> dict[str, Any]:
        devs = discover_all_devices()
        vlist = devs.get("video", [])
        alist = devs.get("audio", [])
        with self._lock:
            cap = self.config["capture"]
            cur_v = str(cap.get("video_device", "/dev/video0"))
            cur_a = str(cap.get("audio_device", "hw:1,0"))
            need_v = force_scan or not Path(cur_v).exists()

            if need_v and vlist:
                # Prefer USB/HDMI capture devices over built-in laptop webcams
                preferred = next(
                    (
                        v for v in vlist
                        if any(k in v.get("name", "").lower() for k in ("hdmi", "capture", "usb video", "cam link", "elgato", "avermedia", "uvc"))
                    ),
                    vlist[0],
                )
                cap["video_device"] = preferred["device"]

            # Match ALSA capture card if audio device changed or on refresh
            existing_alsa_ids = {a.get("id") for a in alist}
            if (force_scan or (cur_a and cur_a not in existing_alsa_ids)) and alist:
                pref_a = next(
                    (
                        a for a in alist
                        if any(k in (a.get("card_name", "") + " " + a.get("device_name", "")).lower() for k in ("hdmi", "capture", "usb audio", "cam link", "elgato"))
                    ),
                    alist[0],
                )
                cap["audio_device"] = pref_a["id"]
            save_config(self.config)
        return devs

    def _terminate_capture_proc_only(self) -> None:
        """Stop ONLY the capture FFmpeg process and wait for clean exit without closing hub subscribers."""
        with self._lock:
            if self._hub is not None:
                self._hub.detach_source()
            self._capture_running = False
            proc = self._capture_proc
            self._capture_proc = None

        if proc is not None:
            try:
                if proc.poll() is None:
                    proc.send_signal(signal.SIGINT)
                    proc.wait(timeout=3.5)
            except subprocess.TimeoutExpired:
                try:
                    proc.kill()
                    proc.wait(timeout=2.0)
                except Exception:
                    pass
            except Exception:
                pass
            finally:
                try:
                    proc.wait(timeout=0.5)
                except Exception:
                    pass

    def refresh_capture(self) -> dict[str, Any]:
        """
        Stream-safe USB capture card refresh: re-scans V4L2/ALSA devices and restarts ONLY
        the capture FFmpeg ingest while keeping the MatroskaIngestHub and any active
        YouTube livestreams / recordings alive without dropping!
        """
        with self._refresh_lock:
            with self._lock:
                if self._recovery_timer:
                    self._recovery_timer.cancel()
                    self._recovery_timer = None
            self._terminate_capture_proc_only()
            # Give kernel USB/V4L2 driver a brief moment to release /dev/videoX cleanly
            time.sleep(0.25)
            devs = self._auto_select_capture_devices(force_scan=True)
            res = self.start_capture(reuse_hub=True)
            return {
                "status": res.get("status", "started"),
                "devices": devs,
                "config": self.get_public_config(),
                "capture": self.get_status()["capture"],
            }

    def _ensure_alsa_unmuted(self, adev: str) -> None:
        """
        USB HDMI capture cards often reset ALSA 'Digital In Capture Switch'
        to OFF upon replug/reboot. Ensure capture switches on the card are enabled before FFmpeg opens it.
        """
        m = re.search(r"(?:plug)?hw:(\d+)", adev)
        if not m:
            return
        card = m.group(1)
        for cmd in (
            ["amixer", "-c", card, "cset", "name=Digital In Capture Switch", "on"],
            ["amixer", "-c", card, "sset", "Digital In", "cap", "unmute"],
        ):
            try:
                subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=2.0, check=False)
            except Exception:
                pass

    def start_capture(self, reuse_hub: bool = True) -> dict[str, Any]:
        with self._lock:
            self._capture_wanted = True
            if self._capture_running and self._capture_proc and self._capture_proc.poll() is None:
                return {"status": "already_running", "pid": self._capture_proc.pid}

            cap = self.config["capture"]
            vdev = cap.get("video_device", "/dev/video0")
            if not Path(vdev).exists():
                self._auto_select_capture_devices(force_scan=False)
                vdev = cap.get("video_device", "/dev/video0")
            adev = cap.get("audio_device", "hw:1,0")
            w = int(cap.get("width", 1920))
            h = int(cap.get("height", 1080))
            fps = int(cap.get("fps", 60))
            fmt = cap.get("input_format", "mjpeg")
            sr = int(cap.get("audio_sample_rate", 48000))
            ch = int(cap.get("audio_channels", 2))

            if not Path(vdev).exists():
                self._capture_last_error = f"Video device {vdev} not found (USB unplugged or loose)"
                raise RuntimeError(self._capture_last_error)

            if adev:
                self._ensure_alsa_unmuted(adev)

            cmd = [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-loglevel",
                "warning",
                "-f",
                "v4l2",
                "-input_format",
                fmt,
                "-video_size",
                f"{w}x{h}",
                "-framerate",
                str(fps),
                "-timestamps",
                "mono2abs",
                "-thread_queue_size",
                "2048",
                "-i",
                vdev,
            ]
            if adev:
                cmd.extend(
                    [
                        "-f",
                        "alsa",
                        "-channels",
                        str(ch),
                        "-sample_rate",
                        str(sr),
                        "-thread_queue_size",
                        "4096",
                        "-i",
                        adev,
                    ]
                )
            cmd.extend(
                [
                    "-c:v",
                    "copy",
                ]
            )
            if adev:
                # Batch ALSA micro-chunks (1.95ms) into clean 1024-sample PCM frames so Matroska 1ms PTS stays exact
                cmd.extend(["-af", "asetnsamples=n=1024:p=0", "-c:a", "pcm_s16le"])
            cmd.extend(
                [
                    "-f",
                    "matroska",
                    "-cluster_time_limit",
                    "50",
                    "-live",
                    "1",
                    "pipe:1",
                ]
            )

            self._capture_last_error = ""
            logger.info("Starting capture ingest: %s %dx%d@%dfps + %s", vdev, w, h, fps, adev)
            proc = subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                bufsize=0,
            )
            is_reattach = bool(reuse_hub and self._hub is not None and self._hub.has_subscribers())
            if is_reattach and self._hub is not None:
                hub = self._hub
            else:
                if self._hub is not None and not self._hub.has_subscribers():
                    self._hub.stop()
                hub = MatroskaIngestHub(on_eof=self._on_capture_eof)
            hub.start(proc.stdout)

            self._capture_proc = proc
            self._hub = hub
            self._capture_running = True
            self._capture_started_at = time.monotonic()
            self._sync_live_audio_controls()

            self._capture_stderr_thread = threading.Thread(
                target=self._read_capture_stderr, args=(proc,), daemon=True, name="capture-stderr"
            )
            self._capture_stderr_thread.start()

        # Wait briefly outside lock for header / first valid JPEG readiness
        ready = hub.wait_reattach_ready(timeout=5.0) if is_reattach else hub.wait_header(timeout=5.0)
        if not ready or proc.poll() is not None:
            err = self._capture_last_error or "Capture failed to emit Matroska header"
            self._terminate_capture_proc_only()
            raise RuntimeError(err)

        return {"status": "started", "pid": proc.pid}

    def start_capture_auto(self) -> None:
        """Start capture on server boot, scheduling recovery if USB/ALSA is still initializing."""
        try:
            self.start_capture()
        except Exception as exc:
            logger.warning("Capture auto-start deferred (%s); retrying in 3.0s", exc)
            with self._lock:
                self._capture_wanted = True
                if self._recovery_timer:
                    self._recovery_timer.cancel()
                self._recovery_timer = threading.Timer(3.0, self._attempt_capture_recovery)
                self._recovery_timer.daemon = True
                self._recovery_timer.start()

    def _read_capture_stderr(self, proc: subprocess.Popen) -> None:
        if proc.stderr is None:
            return
        try:
            for raw_line in iter(proc.stderr.readline, b""):
                line = raw_line.decode("utf-8", errors="replace").strip()
                if not line:
                    continue
                # Filter benign initial UVC warmup message
                if "No JPEG data found in image" in line or "Found EOI before any SOF" in line:
                    continue
                if "deprecated" in line or "Guessed Channel Layout" in line:
                    continue
                logger.warning("[capture ffmpeg] %s", line)
                self._capture_last_error = line
        except Exception:
            pass

    def _on_capture_eof(self) -> None:
        proc_to_reap: subprocess.Popen | None = None
        with self._lock:
            was_wanted = self._capture_wanted
            self._capture_running = False
            proc_to_reap = self._capture_proc
            self._capture_proc = None
            if not was_wanted:
                pass
            else:
                self._capture_restarts += 1
                delay = min(5.0, 1.0 + 0.5 * min(self._capture_restarts, 8))
                logger.error("Capture ingest stopped unexpectedly! Scheduling stream-safe recovery in %.1fs", delay)
                if self._recovery_timer:
                    self._recovery_timer.cancel()
                self._recovery_timer = threading.Timer(delay, self._attempt_capture_recovery)
                self._recovery_timer.daemon = True
                self._recovery_timer.start()

        if proc_to_reap is not None:
            try:
                if proc_to_reap.poll() is None:
                    proc_to_reap.terminate()
                proc_to_reap.wait(timeout=2.0)
            except Exception:
                try:
                    proc_to_reap.kill()
                    proc_to_reap.wait(timeout=1.0)
                except Exception:
                    pass

    def _attempt_capture_recovery(self) -> None:
        if not self._refresh_lock.acquire(blocking=False):
            return
        try:
            with self._lock:
                if not self._capture_wanted:
                    return
                if self._capture_running and self._capture_proc and self._capture_proc.poll() is None:
                    return
            try:
                self._auto_select_capture_devices(force_scan=False)
                self.start_capture(reuse_hub=True)
                logger.info("Capture ingest recovered successfully (active streams preserved).")
                with self._lock:
                    self._capture_last_error = ""
            except Exception as exc:
                logger.error("Capture recovery attempt failed: %s (retrying in 3s)", exc)
                with self._lock:
                    if self._capture_wanted:
                        self._recovery_timer = threading.Timer(3.0, self._attempt_capture_recovery)
                        self._recovery_timer.daemon = True
                        self._recovery_timer.start()
        finally:
            self._refresh_lock.release()

    def stop_capture(self, keep_wanted: bool = False) -> dict[str, Any]:
        with self._lock:
            if not keep_wanted:
                self._capture_wanted = False
                if self._recovery_timer:
                    self._recovery_timer.cancel()
                    self._recovery_timer = None

            # Stop downstream pipelines first
            self.stop_recording()
            for target in list(self._streams.keys()):
                self.stop_stream(target)

            self._capture_running = False
            if self._hub:
                self._hub.stop()
            proc = self._capture_proc
            self._capture_proc = None

        if proc is not None:
            try:
                if proc.poll() is None:
                    proc.send_signal(signal.SIGINT)
                    proc.wait(timeout=4.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=2.0)
            except Exception:
                pass
        return {"status": "stopped"}

    def ensure_capture_running(self) -> MatroskaIngestHub:
        with self._lock:
            if self._hub and self._capture_running and self._capture_proc and self._capture_proc.poll() is None:
                return self._hub
        self.start_capture()
        assert self._hub is not None
        return self._hub

    # ------------------------------------------------------------------
    # Shared Subscriber Pipeline Launcher
    # ------------------------------------------------------------------
    def _build_audio_filter(self, reset_pts: bool = False) -> str:
        aud = self.config.get("audio", {})
        offset_ms = int(aud.get("sync_offset_ms", 0))
        filters: list[str] = []
        if reset_pts:
            filters.append("asetpts=PTS-STARTPTS")
        if offset_ms > 0:
            filters.append(f"adelay={offset_ms}|{offset_ms}")
        return ",".join(filters)

    def _effective_color_values(self) -> tuple[float, float, float, float, float, float]:
        c = self.config.get("video_color") or {}
        if not c.get("enabled", False):
            return (0.0, 1.0, 1.0, 1.0, 0.0, 0.0)
        b = max(-0.5, min(0.5, float(c.get("brightness", 0.0) or 0.0)))
        ct = max(0.5, min(2.0, float(c.get("contrast", 1.0) or 1.0)))
        sat = max(0.0, min(2.5, float(c.get("saturation", 1.0) or 1.0)))
        gam = max(0.5, min(2.0, float(c.get("gamma", 1.0) or 1.0)))
        hue = max(-180.0, min(180.0, float(c.get("hue", 0.0) or 0.0)))
        sharp = max(0.0, min(2.0, float(c.get("sharpness", 0.0) or 0.0)))
        return (b, ct, sat, gam, hue, sharp)

    def _build_live_color_filter(self, zmq_port: int) -> str:
        b, ct, sat, gam, hue, sharp = self._effective_color_values()
        parts: list[str] = []
        if zmq_port > 0 and _get_libzmq() is not None:
            parts.append(f"zmq=b='tcp\\://127.0.0.1\\:{zmq_port}'")
        parts.append(
            f"eq@grade=brightness={b:.3f}:contrast={ct:.3f}:saturation={sat:.3f}:gamma={gam:.3f}:eval=frame"
        )
        parts.append(f"hue@gradehue=h={hue:.1f}")
        if sharp >= 0.05:
            parts.append(f"unsharp=5:5:{sharp:.2f}:5:5:0.0")
        return ",".join(parts)

    def _build_color_filter(self, vaapi: bool = False) -> str:
        b, ct, sat, gam, hue, sharp = self._effective_color_values()
        neutral = (
            abs(b) < 0.005
            and abs(ct - 1.0) < 0.005
            and abs(sat - 1.0) < 0.005
            and abs(gam - 1.0) < 0.005
            and abs(hue) < 0.5
            and sharp < 0.05
        )
        if neutral:
            return ""
        if vaapi:
            return f"procamp_vaapi=b={b * 100.0:.1f}:c={ct:.3f}:s={sat:.3f}:h={hue:.1f}"
        parts = [f"eq=brightness={b:.3f}:contrast={ct:.3f}:saturation={sat:.3f}:gamma={gam:.3f}"]
        if abs(hue) >= 0.5:
            parts.append(f"hue=h={hue:.1f}")
        if sharp >= 0.05:
            parts.append(f"unsharp=5:5:{sharp:.2f}:5:5:0.0")
        return ",".join(parts)

    def _sync_live_video_color(self) -> None:
        b, ct, sat, gam, hue, _ = self._effective_color_values()
        ports: list[int] = []
        with self._lock:
            if self._recording and self._recording.active and self._recording.zmq_port > 0:
                ports.append(self._recording.zmq_port)
            for pipe in self._streams.values():
                if pipe and pipe.active and pipe.zmq_port > 0:
                    ports.append(pipe.zmq_port)
        if not ports:
            return
        cmds = [
            f"eq@grade brightness {b:.3f}",
            f"eq@grade contrast {ct:.3f}",
            f"eq@grade saturation {sat:.3f}",
            f"eq@grade gamma {gam:.3f}",
            f"hue@gradehue h {hue:.1f}",
        ]

        def _push() -> None:
            for p in ports:
                _send_ffmpeg_zmq_commands(p, cmds)

        threading.Thread(target=_push, daemon=True, name="zmq-color-sync").start()

    def _build_audio_mix_args(
        self, base_input_idx: int, reset_pts: bool
    ) -> tuple[list[str], list[str], list[str]]:
        """
        Returns (extra_audio_inputs, extra_filter_parts, audio_map_and_af_args).
        Live mute & volume are applied dynamically in MatroskaIngestHub and AudioStreamBridge
        so muting/unmuting works in real time during active livestreams and recordings.
        """
        self._sync_live_audio_controls()
        aud = self.config.get("audio", {})
        mic_on = bool(aud.get("mic_enabled", False))
        desk_on = bool(aud.get("desktop_bridge_enabled", False))
        discord_on = bool(aud.get("discord_enabled", True))

        if not mic_on and not desk_on and not discord_on:
            afilter = self._build_audio_filter(reset_pts=reset_pts)
            args = ["-map", "0:a:0?"]
            if afilter:
                args.extend(["-af", afilter])
            return [], [], args

        extra_in: list[str] = []
        fparts: list[str] = []
        mix_labels: list[str] = []
        idx = base_input_idx

        base_af = self._build_audio_filter(reset_pts=reset_pts)
        if base_af:
            fparts.append(f"[0:a:0]{base_af}[aud_main]")
            mix_labels.append("[aud_main]")
        else:
            mix_labels.append("[0:a:0]")

        if mic_on:
            extra_in.extend([
                "-probesize", "32", "-analyzeduration", "0",
                "-f", "s16le", "-ar", "48000", "-ac", "2",
                "-thread_queue_size", "1024", "-i", f"tcp://127.0.0.1:{self.mic_bridge.port}",
            ])
            mix_labels.append(f"[{idx}:a:0]")
            idx += 1

        if desk_on:
            extra_in.extend([
                "-probesize", "32", "-analyzeduration", "0",
                "-f", "s16le", "-ar", "48000", "-ac", "2",
                "-thread_queue_size", "1024", "-i", f"tcp://127.0.0.1:{self.desktop_bridge.port}",
            ])
            mix_labels.append(f"[{idx}:a:0]")
            idx += 1

        if discord_on:
            extra_in.extend([
                "-probesize", "32", "-analyzeduration", "0",
                "-f", "s16le", "-ar", "48000", "-ac", "2",
                "-thread_queue_size", "1024", "-i", f"tcp://127.0.0.1:{self.discord_bridge.port}",
            ])
            mix_labels.append(f"[{idx}:a:0]")
            idx += 1

        fparts.append(
            f"{''.join(mix_labels)}amix=inputs={len(mix_labels)}:duration=first:dropout_transition=0:normalize=0[aout]"
        )
        return extra_in, fparts, ["-map", "[aout]"]

    def _spawn_subscriber_pipeline(
        self,
        name: str,
        kind: str,
        cmd: list[str],
        output_path: str = "",
        mode: str = "",
        scene_id: str = "",
        secrets: list[str] | None = None,
        use_vaapi: bool = False,
    ) -> OutputPipeline:
        hub = self.ensure_capture_running()
        sub = hub.subscribe(name)

        env = _vaapi_env() if use_vaapi else os.environ.copy()
        secrets_list = secrets or []
        safe_cmd = _redact(" ".join(cmd), secrets_list)
        logger.info("Starting %s pipeline (%s): %s", kind, mode, safe_cmd)

        proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            env=env,
            bufsize=0,
        )

        pipe = OutputPipeline(
            name=name,
            kind=kind,
            proc=proc,
            subscriber=sub,
            active=True,
            started_at=time.monotonic(),
            output_path=output_path,
            mode=mode,
            scene_id=scene_id,
            secrets=secrets_list,
        )

        def feed_loop() -> None:
            try:
                assert proc.stdin is not None
                while pipe.active:
                    chunk = sub.q.get()
                    if chunk is None:
                        break
                    proc.stdin.write(chunk)
                    proc.stdin.flush()
            except (BrokenPipeError, OSError):
                pass
            finally:
                try:
                    if proc.stdin:
                        proc.stdin.close()
                except Exception:
                    pass

        def stderr_loop() -> None:
            if proc.stderr is None:
                return
            try:
                buf = ""
                while True:
                    ch = proc.stderr.read(256)
                    if not ch:
                        break
                    buf += ch.decode("utf-8", errors="replace")
                    lines = re.split(r"[\r\n]+", buf)
                    buf = lines.pop()
                    for line in lines:
                        line = line.strip()
                        if not line:
                            continue
                        if "frame=" in line:
                            m_fr = re.search(r"frame=\s*(\d+)", line)
                            m_fps = re.search(r"fps=\s*([\d.]+)", line)
                            m_spd = re.search(r"speed=\s*([\d.]+)x", line)
                            m_br = re.search(r"bitrate=\s*([\d.]+)kbits/s", line)
                            m_drp = re.search(r"drop=\s*(\d+)", line)
                            if m_fr:
                                pipe.total_frames = int(m_fr.group(1))
                            if m_fps:
                                pipe.fps = float(m_fps.group(1))
                            if m_spd:
                                pipe.speed = float(m_spd.group(1))
                            if m_br:
                                pipe.bitrate_kbps = float(m_br.group(1))
                            if m_drp:
                                pipe.dropped_frames = int(m_drp.group(1))
                        else:
                            safe_line = _redact(line, pipe.secrets)
                            if "error" in safe_line.lower() or "failed" in safe_line.lower():
                                pipe.last_error = safe_line
                                logger.warning("[%s] %s", pipe.name, safe_line)
            except Exception:
                pass
            finally:
                pipe.active = False
                if hub is not None:
                    hub.unsubscribe(pipe.name)

        pipe.feeder_thread = threading.Thread(target=feed_loop, daemon=True, name=f"feed-{name}")
        pipe.stderr_thread = threading.Thread(target=stderr_loop, daemon=True, name=f"err-{name}")
        pipe.feeder_thread.start()
        pipe.stderr_thread.start()
        return pipe

    def _stop_pipeline(self, pipe: OutputPipeline | None) -> None:
        if pipe is None:
            return
        pipe.active = False
        if self._hub and pipe.subscriber:
            self._hub.unsubscribe(pipe.name)
        if pipe.feeder_thread and pipe.feeder_thread.is_alive():
            pipe.feeder_thread.join(timeout=3.0)
        if pipe.proc is not None and pipe.proc.poll() is None:
            try:
                pipe.proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                pipe.proc.terminate()
                try:
                    pipe.proc.wait(timeout=3.0)
                except subprocess.TimeoutExpired:
                    pipe.proc.kill()
                    pipe.proc.wait(timeout=2.0)

    # ------------------------------------------------------------------
    # Recording Management (Start / Pause / Resume / Stop)
    # ------------------------------------------------------------------
    def _launch_recording_segment(self, out_path: Path, chosen_mode: str, scene: dict[str, Any], orientation: str) -> OutputPipeline:
        rec_cfg = self.config.get("recording", {})
        primary_dev = self.config["capture"].get("video_device", "/dev/video0")
        audio_br = int(rec_cfg.get("audio_bitrate_kbps", 192))

        zmq_port = 0
        if chosen_mode == "passthrough":
            extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(1, reset_pts=False)
            cmd = [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-stats",
                "-f",
                "matroska",
                "-i",
                "pipe:0",
                *extra_aud_in,
                "-avoid_negative_ts",
                "make_zero",
            ]
            if aud_fparts:
                cmd.extend(["-filter_complex", ";".join(aud_fparts)])
            cmd.extend([
                "-map",
                "0:v:0",
                *aud_map,
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                f"{audio_br}k",
                str(out_path),
            ])
            use_vaapi = False
        elif chosen_mode == "x264":
            custom_fps = int(rec_cfg.get("x264_fps", 0) or 0)
            target_fps = max(1, min(120, custom_fps)) if custom_fps > 0 else int(self.config["capture"].get("fps", 60))
            if custom_fps <= 0 and orientation == "portrait":
                target_fps = int(self.config["streaming"]["portrait"].get("fps", 30))
            x264_preset = str(rec_cfg.get("x264_preset", "superfast"))
            if x264_preset not in ("ultrafast", "superfast", "veryfast", "faster"):
                x264_preset = "superfast"
            x264_crf = max(15, min(30, int(rec_cfg.get("x264_crf", 21))))

            has_media_src = any(
                s.get("enabled", True) and s.get("type") in ("webcam", "video")
                for s in scene.get("sources", [])
            )
            zmq_port = _pick_free_local_port() if _get_libzmq() is not None else 0
            cpu_color = self._build_live_color_filter(zmq_port)

            if not has_media_src:
                cw = 1080 if orientation == "portrait" else 1920
                ch = 1920 if orientation == "portrait" else 1080
                ov_bridge = self.overlay_portrait if orientation == "portrait" else self.overlay_landscape
                ov_bridge.mark_dirty()

                hdmi_src = next((s for s in scene.get("sources", []) if s.get("type") == "hdmi"), None)
                bg_color = _ffmpeg_color(scene.get("background_color", "#090b0f"), "0x090b0f")
                if hdmi_src is not None:
                    crop_x = int(hdmi_src.get("crop_x", 0))
                    crop_y = int(hdmi_src.get("crop_y", 0))
                    crop_w = max(2, min(1920 - crop_x, int(hdmi_src.get("crop_w", 1920))))
                    crop_h = max(2, min(1080 - crop_y, int(hdmi_src.get("crop_h", 1080))))
                    dx = int(hdmi_src.get("x", 0))
                    dy = int(hdmi_src.get("y", 0))
                    dw = max(2, int(hdmi_src.get("width", cw)) & ~1)
                    dh = max(2, int(hdmi_src.get("height", ch)) & ~1)
                else:
                    crop_x, crop_y, crop_w, crop_h = 0, 0, 1920, 1080
                    dx, dy, dw, dh = 0, 0, cw, ch

                has_crop = crop_x != 0 or crop_y != 0 or crop_w != 1920 or crop_h != 1080
                needs_pad = dx != 0 or dy != 0 or dw != cw or dh != ch
                fps_part = f"fps={target_fps}," if target_fps != int(self.config["capture"].get("fps", 60)) else ""
                color_suffix = f",{cpu_color}" if cpu_color else ""

                if not has_crop and not needs_pad and dw == cw and dh == ch:
                    base_chain = f"[0:v:0]{fps_part}setpts=PTS-STARTPTS{color_suffix},format=yuv420p[base]"
                else:
                    parts = [f"[0:v:0]{fps_part}setpts=PTS-STARTPTS"]
                    if has_crop:
                        parts.append(f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}")
                    if dw != crop_w or dh != crop_h:
                        parts.append(f"scale={dw}:{dh}:flags=fast_bilinear")
                    if needs_pad:
                        parts.append(f"pad={cw}:{ch}:{dx}:{dy}:color={bg_color}")
                    if cpu_color:
                        parts.append(cpu_color)
                    parts.append("format=yuv420p")
                    base_chain = ",".join(parts) + "[base]"

                ov_in = [
                    "-probesize", "32",
                    "-analyzeduration", "0",
                    "-f", "rawvideo",
                    "-pix_fmt", "rgba",
                    "-video_size", f"{cw}x{ch}",
                    "-framerate", str(ov_bridge.fps),
                    "-thread_queue_size", "8",
                    "-i", f"tcp://127.0.0.1:{ov_bridge.port}",
                ]
                vfilter = (
                    f"{base_chain};"
                    f"[1:v]format=yuva420p,setpts=PTS-STARTPTS[ov];"
                    f"[base][ov]overlay=x=0:y=0:eof_action=repeat:shortest=1:format=yuv420[vx264]"
                )
                extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(2, reset_pts=True)
                full_fcomplex = ";".join([vfilter, *aud_fparts]) if aud_fparts else vfilter
                cmd = [
                    "ffmpeg",
                    "-y",
                    "-hide_banner",
                    "-stats",
                    "-probesize",
                    "512k",
                    "-analyzeduration",
                    "200000",
                    "-f",
                    "matroska",
                    "-i",
                    "pipe:0",
                    *ov_in,
                    *extra_aud_in,
                    "-avoid_negative_ts",
                    "make_zero",
                    "-filter_complex",
                    full_fcomplex,
                    "-map",
                    "[vx264]",
                    *aud_map,
                    "-r",
                    str(target_fps),
                    "-c:v",
                    "libx264",
                    "-preset",
                    x264_preset,
                    "-crf",
                    str(x264_crf),
                    "-threads",
                    "4",
                    "-g",
                    str(max(target_fps, target_fps * 2)),
                    "-c:a",
                    "aac",
                    "-b:a",
                    f"{audio_br}k",
                    str(out_path),
                ]
                use_vaapi = False
            else:
                color_part = f"{cpu_color}," if cpu_color else ""
                extra_in, fcomplex, v_lbl, _, reset_pts = build_scene_ffmpeg_inputs_and_filter(
                    scene, primary_dev, target_fps=target_fps, emit_preview_stream=False
                )
                base_idx = 1 + extra_in.count("-i")
                extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(base_idx, reset_pts=reset_pts)
                fcomplex_cpu = f"{fcomplex};{v_lbl}scale_vaapi=format=nv12,hwdownload,format=nv12,{color_part}format=yuv420p[vx264]"
                full_fcomplex = ";".join([fcomplex_cpu, *aud_fparts]) if aud_fparts else fcomplex_cpu
                cmd = [
                    "ffmpeg",
                    "-y",
                    "-hide_banner",
                    "-stats",
                    "-init_hw_device",
                    "vaapi=va:/dev/dri/renderD128",
                    "-filter_hw_device",
                    "va",
                    "-hwaccel",
                    "vaapi",
                    "-hwaccel_device",
                    "va",
                    "-hwaccel_output_format",
                    "vaapi",
                    "-f",
                    "matroska",
                    "-i",
                    "pipe:0",
                    *extra_in,
                    *extra_aud_in,
                    "-avoid_negative_ts",
                    "make_zero",
                    "-filter_complex",
                    full_fcomplex,
                    "-map",
                    "[vx264]",
                    *aud_map,
                    "-r",
                    str(target_fps),
                    "-c:v",
                    "libx264",
                    "-preset",
                    x264_preset,
                    "-crf",
                    str(x264_crf),
                    "-threads",
                    "3",
                    "-g",
                    str(max(target_fps, target_fps * 2)),
                    "-c:a",
                    "aac",
                    "-b:a",
                    f"{audio_br}k",
                    str(out_path),
                ]
                use_vaapi = True
        else:
            custom_fps = int(rec_cfg.get("vaapi_fps", 0) or 0)
            target_fps = max(1, min(120, custom_fps)) if custom_fps > 0 else int(self.config["capture"].get("fps", 60))
            if custom_fps <= 0 and orientation == "portrait":
                target_fps = int(self.config["streaming"]["portrait"].get("fps", 30))

            has_media_src = any(
                s.get("enabled", True) and s.get("type") in ("webcam", "video")
                for s in scene.get("sources", [])
            )
            if not has_media_src:
                cw = 1080 if orientation == "portrait" else 1920
                ch = 1920 if orientation == "portrait" else 1080
                ov_bridge = self.overlay_portrait if orientation == "portrait" else self.overlay_landscape
                ov_bridge.mark_dirty()

                hdmi_src = next((s for s in scene.get("sources", []) if s.get("type") == "hdmi"), None)
                bg_color = _ffmpeg_color(scene.get("background_color", "#090b0f"), "0x090b0f")
                if hdmi_src is not None:
                    crop_x = int(hdmi_src.get("crop_x", 0))
                    crop_y = int(hdmi_src.get("crop_y", 0))
                    crop_w = max(2, min(1920 - crop_x, int(hdmi_src.get("crop_w", 1920))))
                    crop_h = max(2, min(1080 - crop_y, int(hdmi_src.get("crop_h", 1080))))
                    dx = int(hdmi_src.get("x", 0))
                    dy = int(hdmi_src.get("y", 0))
                    dw = max(2, int(hdmi_src.get("width", cw)) & ~1)
                    dh = max(2, int(hdmi_src.get("height", ch)) & ~1)
                else:
                    crop_x, crop_y, crop_w, crop_h = 0, 0, 1920, 1080
                    dx, dy, dw, dh = 0, 0, cw, ch

                has_crop = crop_x != 0 or crop_y != 0 or crop_w != 1920 or crop_h != 1080
                needs_pad = dx != 0 or dy != 0 or dw != cw or dh != ch
                fps_part = f"fps={target_fps}," if target_fps != int(self.config["capture"].get("fps", 60)) else ""
                zmq_port = _pick_free_local_port() if _get_libzmq() is not None else 0
                cpu_color = self._build_live_color_filter(zmq_port)
                color_suffix = f",{cpu_color}" if cpu_color else ""

                if not has_crop and not needs_pad and dw == cw and dh == ch:
                    base_chain = (
                        f"[0:v]{fps_part}scale_vaapi=w={cw}:h={ch}:format=nv12,"
                        f"hwdownload,format=nv12,setpts=PTS-STARTPTS{color_suffix}[base]"
                    )
                elif not has_crop:
                    base_chain = (
                        f"[0:v]{fps_part}scale_vaapi=w={dw}:h={dh}:format=nv12,"
                        f"pad_vaapi=w={cw}:h={ch}:x={dx}:y={dy}:color={bg_color},"
                        f"hwdownload,format=nv12,setpts=PTS-STARTPTS{color_suffix}[base]"
                    )
                else:
                    parts = [
                        f"[0:v]{fps_part}scale_vaapi=format=nv12,hwdownload,format=nv12,setpts=PTS-STARTPTS",
                        f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}",
                    ]
                    if dw != crop_w or dh != crop_h:
                        parts.append(f"scale={dw}:{dh}:flags=fast_bilinear")
                    if needs_pad:
                        parts.append(f"pad={cw}:{ch}:{dx}:{dy}:color={bg_color}")
                    if cpu_color:
                        parts.append(cpu_color)
                    base_chain = ",".join(parts) + "[base]"

                extra_in = [
                    "-probesize", "32",
                    "-analyzeduration", "0",
                    "-f", "rawvideo",
                    "-pix_fmt", "rgba",
                    "-video_size", f"{cw}x{ch}",
                    "-framerate", str(ov_bridge.fps),
                    "-thread_queue_size", "8",
                    "-i", f"tcp://127.0.0.1:{ov_bridge.port}",
                ]
                fcomplex = (
                    f"{base_chain};"
                    f"[1:v]format=yuva420p,setpts=PTS-STARTPTS[ov];"
                    f"[base][ov]overlay=x=0:y=0:eof_action=repeat:shortest=1:format=yuv420,format=nv12,hwupload[vout]"
                )
                v_lbl = "[vout]"
                extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(2, reset_pts=True)
            else:
                extra_in, fcomplex, v_lbl, _, reset_pts = build_scene_ffmpeg_inputs_and_filter(
                    scene, primary_dev, target_fps=target_fps, emit_preview_stream=False
                )
                vaapi_color = self._build_color_filter(vaapi=True)
                if vaapi_color:
                    fcomplex = f"{fcomplex};{v_lbl}{vaapi_color}[vcol]"
                    v_lbl = "[vcol]"
                base_idx = 1 + extra_in.count("-i")
                extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(base_idx, reset_pts=reset_pts)

            full_fcomplex = ";".join([fcomplex, *aud_fparts]) if aud_fparts else fcomplex
            rc_mode = str(rec_cfg.get("vaapi_rc_mode", "VBR")).upper()
            vbr = max(1000, min(50000, int(rec_cfg.get("vaapi_bitrate_kbps", 4000))))
            if rc_mode == "CBR":
                vaapi_args = ["-rc_mode", "CBR", "-b:v", f"{vbr}k", "-maxrate", f"{vbr}k", "-bufsize", f"{vbr * 2}k"]
            elif rc_mode == "VBR":
                maxrate = min(60000, int(vbr * 1.5))
                vaapi_args = ["-rc_mode", "VBR", "-b:v", f"{vbr}k", "-maxrate", f"{maxrate}k", "-bufsize", f"{vbr * 2}k"]
            else:
                vaapi_args = ["-rc_mode", "CQP", "-qp", str(int(rec_cfg.get("vaapi_qp", 24)))]

            cmd = [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-stats",
                "-init_hw_device",
                "vaapi=va:/dev/dri/renderD128",
                "-filter_hw_device",
                "va",
                "-hwaccel",
                "vaapi",
                "-hwaccel_device",
                "va",
                "-hwaccel_output_format",
                "vaapi",
                "-f",
                "matroska",
                "-i",
                "pipe:0",
                *extra_in,
                *extra_aud_in,
                "-avoid_negative_ts",
                "make_zero",
                "-filter_complex",
                full_fcomplex,
                "-map",
                v_lbl,
                *aud_map,
                "-r",
                str(target_fps),
                "-c:v",
                "h264_vaapi",
                *vaapi_args,
                "-async_depth",
                "4",
                "-g",
                str(max(target_fps, target_fps * 2)),
                "-bf",
                "0",
                "-c:a",
                "aac",
                "-b:a",
                f"{audio_br}k",
                str(out_path),
            ]
            use_vaapi = True

        pipe = self._spawn_subscriber_pipeline(
            name=f"recorder-{int(time.time() * 1000)}",
            kind="recording",
            cmd=cmd,
            output_path=str(out_path),
            mode=chosen_mode,
            scene_id=scene.get("id", ""),
            use_vaapi=use_vaapi,
        )
        pipe.zmq_port = zmq_port
        return pipe

    def start_recording(self, mode: str | None = None, scene_id: str | None = None, orientation: str = "landscape") -> dict[str, Any]:
        with self._lock:
            if (self._recording and self._recording.active and self._recording.proc and self._recording.proc.poll() is None) or self._rec_paused:
                return {"status": "already_recording", "path": self._rec_final_path}

            rec_cfg = self.config.get("recording", {})
            rec_dir = Path(rec_cfg.get("directory") or RECORDINGS_DIR)
            rec_dir.mkdir(parents=True, exist_ok=True)
            chosen_mode = mode or rec_cfg.get("mode", "passthrough")
            scene = self.get_scene(orientation, scene_id)
            primary_dev = self.config["capture"].get("video_device", "/dev/video0")

            if chosen_mode == "passthrough" and not is_pure_passthrough_scene(scene, primary_dev):
                chosen_mode = "vaapi"

            ts = datetime.now().strftime("%Y%m%d_%H%M%S")
            raw_pref = "".join(c for c in str(rec_cfg.get("filename_prefix", "capture")) if c.isalnum() or c in ("-", "_")) or "capture"
            prefix = f"{raw_pref}_portrait" if orientation == "portrait" else raw_pref
            ext = "mp4" if (chosen_mode in ("vaapi", "x264") and str(rec_cfg.get("container", "mkv")).lower() == "mp4") else "mkv"
            final_path = rec_dir / f"{prefix}_{ts}.{ext}"
            part_path = rec_dir / f".{prefix}_{ts}.part1.{ext}"

            self._rec_paused = False
            self._rec_parts = [str(part_path)]
            self._rec_final_path = str(final_path)
            self._rec_elapsed_before_pause = 0.0
            self._rec_mode = chosen_mode
            self._rec_orientation = orientation
            self._rec_scene_id = scene.get("id", "")

            self._recording = self._launch_recording_segment(part_path, chosen_mode, scene, orientation)
            return {
                "status": "recording",
                "mode": chosen_mode,
                "path": str(final_path),
                "filename": final_path.name,
            }

    def pause_recording(self) -> dict[str, Any]:
        with self._lock:
            if self._rec_paused:
                return {"status": "paused"}
            rec = self._recording
            if rec is None or not rec.active:
                return {"status": "idle"}
            self._rec_elapsed_before_pause += max(0.0, time.monotonic() - rec.started_at)
            self._recording = None
            self._rec_paused = True
        self._stop_pipeline(rec)
        return {"status": "paused", "elapsed_sec": round(self._rec_elapsed_before_pause, 1)}

    def resume_recording(self) -> dict[str, Any]:
        with self._lock:
            if not self._rec_paused or not self._rec_final_path:
                return {"status": "not_paused"}
            final_path = Path(self._rec_final_path)
            part_idx = len(self._rec_parts) + 1
            part_path = final_path.with_name(f".{final_path.stem}.part{part_idx}{final_path.suffix}")
            scene = self.get_scene(self._rec_orientation, self._rec_scene_id)
            self._rec_parts.append(str(part_path))
            self._rec_paused = False
            self._recording = self._launch_recording_segment(
                part_path, self._rec_mode, scene, self._rec_orientation
            )
            return {"status": "recording", "filename": final_path.name}

    def stop_recording(self) -> dict[str, Any]:
        with self._lock:
            rec = self._recording
            self._recording = None
            was_paused = self._rec_paused
            self._rec_paused = False
            parts = list(self._rec_parts)
            final_path = Path(self._rec_final_path) if self._rec_final_path else None
            self._rec_parts = []
            self._rec_final_path = ""
            self._rec_elapsed_before_pause = 0.0

        if rec is None and not was_paused:
            return {"status": "idle"}

        frames = rec.total_frames if rec else 0
        if rec is not None:
            self._stop_pipeline(rec)

        existing_parts = [Path(p) for p in parts if Path(p).exists() and Path(p).stat().st_size > 0]
        if final_path and existing_parts:
            if len(existing_parts) == 1:
                existing_parts[0].replace(final_path)
            else:
                list_file = final_path.with_suffix(".concat.txt")
                list_file.write_text(
                    "\n".join(f"file '{p.as_posix()}'" for p in existing_parts),
                    encoding="utf-8",
                )
                try:
                    subprocess.run(
                        [
                            "ffmpeg",
                            "-y",
                            "-hide_banner",
                            "-loglevel",
                            "error",
                            "-f",
                            "concat",
                            "-safe",
                            "0",
                            "-i",
                            str(list_file),
                            "-c",
                            "copy",
                            str(final_path),
                        ],
                        check=True,
                        timeout=60,
                    )
                finally:
                    list_file.unlink(missing_ok=True)
                    for p in existing_parts:
                        p.unlink(missing_ok=True)

        size = final_path.stat().st_size if (final_path and final_path.exists()) else 0
        return {
            "status": "stopped",
            "path": str(final_path) if final_path else "",
            "filename": final_path.name if final_path else "",
            "size_bytes": size,
            "frames": frames,
        }

    def _probe_summary(self, p: Path, st: os.stat_result) -> tuple[str, float]:
        key = str(p)
        cached = self._probe_cache.get(key)
        if cached and cached[0] == st.st_size and cached[1] == st.st_mtime_ns:
            return cached[2], cached[3]
        codec = ""
        dur = 0.0
        try:
            info = probe_media_file(p)
            codec = str((info.get("video") or {}).get("codec") or "")
            dur = float(info.get("duration_sec") or 0.0)
        except Exception:
            pass
        self._probe_cache[key] = (st.st_size, st.st_mtime_ns, codec, dur)
        return codec, dur

    def get_storage_status(self) -> dict[str, Any]:
        rec_cfg = self.config.get("recording", {})
        rec_dir = Path(rec_cfg.get("directory") or RECORDINGS_DIR)
        rec_dir.mkdir(parents=True, exist_ok=True)
        du = shutil.disk_usage(rec_dir)
        free_gb = du.free / (1024 ** 3)
        total_gb = du.total / (1024 ** 3)
        used_pct = (du.used / du.total * 100.0) if du.total > 0 else 0.0
        warn_gb = float(rec_cfg.get("storage_warn_gb", 5.0) or 5.0)
        crit_gb = float(rec_cfg.get("storage_crit_gb", 2.0) or 2.0)
        rec_bytes = 0
        try:
            for p in rec_dir.iterdir():
                if p.is_file() and (p.suffix.lower() in (".mkv", ".mp4") or p.name.startswith(".")):
                    rec_bytes += p.stat().st_size
        except Exception:
            pass
        level = "ok"
        if free_gb <= crit_gb:
            level = "critical"
        elif free_gb <= warn_gb:
            level = "low"
        return {
            "free_gb": round(free_gb, 2),
            "total_gb": round(total_gb, 2),
            "used_percent": round(used_pct, 1),
            "recordings_gb": round(rec_bytes / (1024 ** 3), 2),
            "warn_gb": round(warn_gb, 1),
            "crit_gb": round(crit_gb, 1),
            "warning_level": level,
        }

    def list_recordings(self) -> list[dict[str, Any]]:
        rec_dir = Path(self.config.get("recording", {}).get("directory") or RECORDINGS_DIR)
        if not rec_dir.exists():
            return []
        items = []
        active_path = self._recording.output_path if (self._recording and self._recording.active) else ""
        rec_files = [p for p in rec_dir.iterdir() if p.is_file() and p.suffix.lower() in (".mkv", ".mp4") and not p.name.startswith(".")]
        for p in sorted(rec_files, key=lambda f: f.stat().st_mtime, reverse=True):
            st = p.stat()
            is_active = str(p) == active_path
            if is_active:
                codec, dur = ("", 0.0)
            else:
                codec, dur = self._probe_summary(p, st)
            items.append(
                {
                    "filename": p.name,
                    "path": str(p),
                    "size_bytes": st.st_size,
                    "modified_at": datetime.fromtimestamp(st.st_mtime).isoformat(),
                    "recording_active": is_active,
                    "codec": codec,
                    "duration_sec": round(dur, 1),
                }
            )
        return items

    def get_compression_status(self) -> dict[str, Any]:
        with self._comp_lock:
            return dict(self._comp_state)

    def start_compression(
        self,
        filename: str,
        crf: int = 20,
        preset: str = "veryfast",
        container: str = "mkv",
    ) -> dict[str, Any]:
        rec_dir = Path(self.config.get("recording", {}).get("directory") or RECORDINGS_DIR).resolve()
        src = (rec_dir / Path(filename).name).resolve()
        if src.parent != rec_dir or not src.exists():
            raise FileNotFoundError(f"Recording not found: {filename}")
        active_path = self._recording.output_path if (self._recording and self._recording.active) else ""
        if str(src) == active_path or (self._rec_final_path and Path(self._rec_final_path).resolve() == src and self._rec_paused):
            raise RuntimeError("Cannot compress a file while it is actively recording")

        crf = max(14, min(32, int(crf)))
        allowed_presets = ("ultrafast", "superfast", "veryfast", "faster", "fast", "medium")
        if preset not in allowed_presets:
            preset = "veryfast"
        ext = "mp4" if str(container).lower() == "mp4" else "mkv"

        probe = probe_media_file(src)
        dur = float(probe.get("duration") or 0.0)
        acodec = str((probe.get("audio") or {}).get("codec") or "")
        src_size = src.stat().st_size

        stem = re.sub(r"_x264_crf\d+$", "", src.stem)
        out_name = f"{stem}_x264_crf{crf}.{ext}"
        out_path = rec_dir / out_name
        idx = 2
        while out_path.exists():
            out_name = f"{stem}_x264_crf{crf}_{idx}.{ext}"
            out_path = rec_dir / out_name
            idx += 1
        tmp_path = rec_dir / f".comp_{out_name}"

        with self._comp_lock:
            if self._comp_state.get("active"):
                raise RuntimeError("Another compression job is already running")
            self._comp_cancel_requested = False
            self._comp_state.update({
                "active": True,
                "source_filename": src.name,
                "output_filename": out_name,
                "preset": preset,
                "crf": crf,
                "progress_pct": 0.0,
                "speed": "",
                "eta_sec": 0.0,
                "source_size_bytes": src_size,
                "output_size_bytes": 0,
                "error": "",
            })

        audio_args = ["-c:a", "copy"] if acodec in ("aac", "opus", "mp3") and not (ext == "mp4" and acodec == "opus") else ["-c:a", "aac", "-b:a", "160k"]
        cmd = [
            "ffmpeg",
            "-y",
            "-hide_banner",
            "-loglevel",
            "warning",
            "-nostats",
            "-progress",
            "pipe:1",
            "-i",
            str(src),
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-vf",
            "format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            str(crf),
            "-threads",
            "3",
            *audio_args,
        ]
        if ext == "mp4":
            cmd.extend(["-movflags", "+faststart"])
        cmd.append(str(tmp_path))

        threading.Thread(
            target=self._run_compression_worker,
            args=(cmd, src, out_path, tmp_path, dur, src_size, preset, crf),
            daemon=True,
            name="offline-compressor",
        ).start()
        return self.get_compression_status()

    def _run_compression_worker(
        self,
        cmd: list[str],
        src: Path,
        out_path: Path,
        tmp_path: Path,
        dur: float,
        src_size: int,
        preset: str,
        crf: int,
    ) -> None:
        logger.info("Starting offline x264 compression: %s -> %s (preset=%s crf=%d)", src.name, out_path.name, preset, crf)
        err_tail: list[str] = []
        proc: subprocess.Popen | None = None
        try:
            proc = subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                preexec_fn=lambda: os.nice(10),
            )
            with self._comp_lock:
                self._comp_proc = proc

            def _read_err() -> None:
                if proc and proc.stderr:
                    for line in iter(proc.stderr.readline, ""):
                        s = line.strip()
                        if s:
                            err_tail.append(s)
                            if len(err_tail) > 12:
                                err_tail.pop(0)

            t_err = threading.Thread(target=_read_err, daemon=True)
            t_err.start()

            cur_us = 0
            cur_speed = ""
            if proc.stdout:
                for raw in iter(proc.stdout.readline, ""):
                    line = raw.strip()
                    if not line or "=" not in line:
                        continue
                    k, v = line.split("=", 1)
                    if k == "out_time_us":
                        try:
                            cur_us = max(0, int(v))
                        except ValueError:
                            pass
                    elif k == "speed":
                        cur_speed = v.strip()
                    elif k in ("progress",):
                        pct = min(99.5, (cur_us / 1_000_000.0) / dur * 100.0) if dur > 0 else 0.0
                        eta = 0.0
                        try:
                            spd_f = float(cur_speed.rstrip("x"))
                            if dur > 0 and spd_f > 0.01:
                                rem_media = max(0.0, dur - cur_us / 1_000_000.0)
                                eta = rem_media / spd_f
                        except ValueError:
                            pass
                        tmp_sz = tmp_path.stat().st_size if tmp_path.exists() else 0
                        with self._comp_lock:
                            self._comp_state["progress_pct"] = round(pct, 1)
                            self._comp_state["speed"] = cur_speed
                            self._comp_state["eta_sec"] = round(eta, 1)
                            self._comp_state["output_size_bytes"] = tmp_sz

            rc = proc.wait()
            t_err.join(timeout=1.5)
            cancelled = self._comp_cancel_requested
            if rc == 0 and not cancelled and tmp_path.exists() and tmp_path.stat().st_size > 0:
                tmp_path.replace(out_path)
                out_sz = out_path.stat().st_size
                saved_pct = (1.0 - (out_sz / src_size)) * 100.0 if src_size > 0 else 0.0
                logger.info(
                    "Compression complete: %s (%.1f MB -> %.1f MB, %.1f%% smaller)",
                    out_path.name,
                    src_size / 1048576.0,
                    out_sz / 1048576.0,
                    saved_pct,
                )
                with self._comp_lock:
                    self._comp_state.update({
                        "active": False,
                        "progress_pct": 100.0,
                        "eta_sec": 0.0,
                        "output_size_bytes": out_sz,
                        "error": "",
                        "last_completed": {
                            "source_filename": src.name,
                            "output_filename": out_path.name,
                            "source_size_bytes": src_size,
                            "output_size_bytes": out_sz,
                            "saved_percent": round(saved_pct, 1),
                        },
                    })
            else:
                tmp_path.unlink(missing_ok=True)
                msg = "Cancelled" if cancelled else ("; ".join(err_tail[-3:]) or f"ffmpeg exited with code {rc}")
                logger.warning("Compression stopped/failed: %s", msg)
                with self._comp_lock:
                    self._comp_state.update({
                        "active": False,
                        "eta_sec": 0.0,
                        "error": msg,
                    })
        except Exception as exc:
            tmp_path.unlink(missing_ok=True)
            with self._comp_lock:
                self._comp_state.update({"active": False, "error": str(exc)})
        finally:
            with self._comp_lock:
                self._comp_proc = None

    def cancel_compression(self) -> dict[str, Any]:
        with self._comp_lock:
            self._comp_cancel_requested = True
            proc = self._comp_proc
        if proc and proc.poll() is None:
            try:
                proc.terminate()
                proc.wait(timeout=3.0)
            except Exception:
                try:
                    proc.kill()
                except Exception:
                    pass
        return self.get_compression_status()

    # ------------------------------------------------------------------
    # Streaming Management (Phase 4 & Phase 5)
    # ------------------------------------------------------------------
    def start_stream(self, target: str = "landscape", scene_id: str | None = None) -> dict[str, Any]:
        if target not in ("landscape", "portrait"):
            raise ValueError("target must be 'landscape' or 'portrait'")
        with self._lock:
            existing = self._streams.get(target)
            if existing and existing.active and existing.proc and existing.proc.poll() is None:
                return {"status": "already_streaming", "target": target}

            st_cfg = self.config.get("streaming", {}).get(target, {})
            rtmp_url = str(st_cfg.get("rtmp_url", "")).strip()
            stream_key = decrypt_secret(str(st_cfg.get("stream_key_enc", "")))
            if not rtmp_url or not stream_key:
                raise ValueError(f"RTMP URL or Stream Key not configured for {target}")

            full_rtmp = rtmp_url.rstrip("/") + "/" + stream_key
            fps = int(st_cfg.get("fps", 30))
            # Dynamic live overlay compositing on Haswell HD 4600 is rock-solid at <=30 fps
            fps = max(10, min(30, fps))
            v_br = int(st_cfg.get("video_bitrate_kbps", 6000 if target == "landscape" else 4500))
            a_br = int(st_cfg.get("audio_bitrate_kbps", 160))

            scene = self.get_scene(target, scene_id)
            cw = 1080 if target == "portrait" else 1920
            ch = 1920 if target == "portrait" else 1080
            ov_bridge = self.overlay_portrait if target == "portrait" else self.overlay_landscape
            ov_bridge.mark_dirty()

            # Build dynamic live video base + persistent live RGBA overlay stream (Input 1)
            # so hiding/removing/adding images, text, browser overlays, BRB, Privacy Shield,
            # Countdown, Banner, or switching scenes updates LIVE within ~250ms with zero drop!
            hdmi_src = next((s for s in scene.get("sources", []) if s.get("type") == "hdmi"), None)
            bg_color = _ffmpeg_color(scene.get("background_color", "#090b0f"), "0x090b0f")
            if hdmi_src is not None:
                crop_x = int(hdmi_src.get("crop_x", 0))
                crop_y = int(hdmi_src.get("crop_y", 0))
                crop_w = max(2, min(1920 - crop_x, int(hdmi_src.get("crop_w", 1920))))
                crop_h = max(2, min(1080 - crop_y, int(hdmi_src.get("crop_h", 1080))))
                dx = int(hdmi_src.get("x", 0))
                dy = int(hdmi_src.get("y", 0))
                dw = max(2, int(hdmi_src.get("width", cw)) & ~1)
                dh = max(2, int(hdmi_src.get("height", ch)) & ~1)
            else:
                crop_x, crop_y, crop_w, crop_h = 0, 0, 1920, 1080
                dx, dy, dw, dh = 0, 0, cw, ch

            has_crop = crop_x != 0 or crop_y != 0 or crop_w != 1920 or crop_h != 1080
            needs_pad = dx != 0 or dy != 0 or dw != cw or dh != ch
            fps_part = f"fps={fps},"
            stream_zmq_port = _pick_free_local_port() if _get_libzmq() is not None else 0
            stream_color = self._build_live_color_filter(stream_zmq_port)
            color_suffix = f",{stream_color}" if stream_color else ""

            if not has_crop and not needs_pad and dw == cw and dh == ch:
                base_chain = f"[0:v]{fps_part}scale_vaapi=w={cw}:h={ch}:format=nv12,hwdownload,format=nv12,setpts=PTS-STARTPTS{color_suffix}[base]"
            elif not has_crop:
                base_chain = (
                    f"[0:v]{fps_part}scale_vaapi=w={dw}:h={dh}:format=nv12,"
                    f"pad_vaapi=w={cw}:h={ch}:x={dx}:y={dy}:color={bg_color},"
                    f"hwdownload,format=nv12,setpts=PTS-STARTPTS{color_suffix}[base]"
                )
            else:
                parts = [
                    f"[0:v]{fps_part}scale_vaapi=format=nv12,hwdownload,format=nv12,setpts=PTS-STARTPTS",
                    f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}",
                ]
                if dw != crop_w or dh != crop_h:
                    parts.append(f"scale={dw}:{dh}:flags=fast_bilinear")
                if needs_pad:
                    parts.append(f"pad={cw}:{ch}:{dx}:{dy}:color={bg_color}")
                if stream_color:
                    parts.append(stream_color)
                base_chain = ",".join(parts) + "[base]"

            extra_in = [
                "-probesize", "32",
                "-analyzeduration", "0",
                "-f", "rawvideo",
                "-pix_fmt", "rgba",
                "-video_size", f"{cw}x{ch}",
                "-framerate", str(ov_bridge.fps),
                "-thread_queue_size", "8",
                "-i", f"tcp://127.0.0.1:{ov_bridge.port}",
            ]
            fcomplex = (
                f"{base_chain};"
                f"[1:v]setpts=PTS-STARTPTS[ov];"
                f"[base][ov]overlay=x=0:y=0:eof_action=repeat:shortest=0:format=yuv420,format=nv12,hwupload[vout]"
            )
            v_lbl = "[vout]"
            base_idx = 2
            extra_aud_in, aud_fparts, aud_map = self._build_audio_mix_args(base_idx, reset_pts=True)
            full_fcomplex = ";".join([fcomplex, *aud_fparts]) if aud_fparts else fcomplex

            cmd = [
                "ffmpeg",
                "-y",
                "-hide_banner",
                "-stats",
                "-init_hw_device",
                "vaapi=va:/dev/dri/renderD128",
                "-filter_hw_device",
                "va",
                "-hwaccel",
                "vaapi",
                "-hwaccel_device",
                "va",
                "-hwaccel_output_format",
                "vaapi",
                "-probesize",
                "512k",
                "-analyzeduration",
                "200000",
                "-f",
                "matroska",
                "-i",
                "pipe:0",
                *extra_in,
                *extra_aud_in,
                "-avoid_negative_ts",
                "make_zero",
                "-filter_complex",
                full_fcomplex,
                "-map",
                v_lbl,
                *aud_map,
                "-r",
                str(fps),
                "-c:v",
                "h264_vaapi",
                "-async_depth",
                "4",
                "-b:v",
                f"{v_br}k",
                "-maxrate",
                f"{v_br}k",
                "-bufsize",
                f"{v_br * 2}k",
                "-g",
                str(fps * 2),
                "-bf",
                "0",
                "-c:a",
                "aac",
                "-b:a",
                f"{a_br}k",
                "-f",
                "flv",
                full_rtmp,
            ]

            pipe = self._spawn_subscriber_pipeline(
                name=f"stream-{target}-{int(time.time())}",
                kind=f"stream_{target}",
                cmd=cmd,
                output_path=rtmp_url,
                mode="h264_vaapi",
                scene_id=scene.get("id", ""),
                secrets=[stream_key],
                use_vaapi=True,
            )
            pipe.zmq_port = stream_zmq_port
            self._streams[target] = pipe
            return {"status": "streaming", "target": target, "scene_id": scene.get("id")}

    def stop_stream(self, target: str = "landscape") -> dict[str, Any]:
        with self._lock:
            pipe = self._streams.pop(target, None)
        if pipe is None:
            return {"status": "idle", "target": target}
        self._stop_pipeline(pipe)
        return {"status": "stopped", "target": target}

    # ------------------------------------------------------------------
    # Telemetry & Preview
    # ------------------------------------------------------------------
    def get_latest_preview_jpeg(self, last_seq: int = 0, timeout: float = 0.5) -> tuple[int, bytes]:
        if not self._hub or not self._capture_running:
            return 0, b""
        return self._hub.get_latest_jpeg(last_seq=last_seq, timeout=timeout)

    def _read_gpu_info(self) -> dict[str, Any]:
        freq_cur = None
        freq_max = None
        for card in ("card1", "card0"):
            p_cur = Path(f"/sys/class/drm/{card}/gt_cur_freq_mhz")
            p_max = Path(f"/sys/class/drm/{card}/gt_max_freq_mhz")
            if p_cur.exists():
                try:
                    freq_cur = int(p_cur.read_text().strip())
                except Exception:
                    pass
            if p_max.exists():
                try:
                    freq_max = int(p_max.read_text().strip())
                except Exception:
                    pass
            if freq_cur is not None:
                break
        return {
            "device": "/dev/dri/renderD128",
            "driver": "Intel HD 4600 (i965 VAAPI)",
            "freq_mhz": freq_cur,
            "max_freq_mhz": freq_max,
        }

    def get_status(self) -> dict[str, Any]:
        vm = psutil.virtual_memory()
        cpu_pct = psutil.cpu_percent(interval=None)
        hub = self._hub

        rec = self._recording
        rec_active = bool(rec and rec.active and rec.proc and rec.proc.poll() is None)
        rec_size = sum(Path(p).stat().st_size for p in self._rec_parts if Path(p).exists())
        if not rec_size and rec and rec.output_path and Path(rec.output_path).exists():
            rec_size = Path(rec.output_path).stat().st_size
        rec_dur = self._rec_elapsed_before_pause + (round(time.monotonic() - rec.started_at, 1) if rec_active and rec else 0.0)

        streams_status = {}
        for target in ("landscape", "portrait"):
            st = self._streams.get(target)
            active = bool(st and st.active and st.proc and st.proc.poll() is None)
            streams_status[target] = {
                "active": active,
                "duration_sec": round(time.monotonic() - st.started_at, 1) if active and st else 0.0,
                "fps": st.fps if active and st else 0.0,
                "bitrate_kbps": st.bitrate_kbps if active and st else 0.0,
                "speed": st.speed if active and st else 0.0,
                "dropped_frames": (st.dropped_frames + (st.subscriber.dropped_clusters if st.subscriber else 0)) if st else 0,
                "scene_id": st.scene_id if st else "",
                "error": st.last_error if st else "",
            }

        cap_cfg = self.config["capture"]
        aud_cfg = self.config.get("audio", {})
        muted = bool(aud_cfg.get("master_muted", False))
        vol = float(aud_cfg.get("master_volume", 1.0))

        return {
            "capture": {
                "running": bool(self._capture_running and self._capture_proc and self._capture_proc.poll() is None),
                "pid": self._capture_proc.pid if self._capture_proc else None,
                "device": cap_cfg.get("video_device"),
                "audio_device": cap_cfg.get("audio_device"),
                "resolution": f"{cap_cfg.get('width', 1920)}x{cap_cfg.get('height', 1080)}",
                "target_fps": int(cap_cfg.get("fps", 60)),
                "actual_fps": hub.capture_fps if hub and self._capture_running else 0.0,
                "video_frames": hub.video_frames if hub else 0,
                "audio_packets": hub.audio_packets if hub else 0,
                "uptime_sec": round(time.monotonic() - self._capture_started_at, 1) if self._capture_running else 0.0,
                "restarts": self._capture_restarts,
                "last_error": self._capture_last_error,
            },
            "audio": {
                "muted": muted,
                "volume": vol,
                "sync_offset_ms": int(aud_cfg.get("sync_offset_ms", 0)),
                "av_sync_diff_ms": hub.av_sync_diff_ms if hub and self._capture_running else 0.0,
                "rms_l_db": -90.0 if muted else (hub.audio_rms_l_db if hub and self._capture_running else -90.0),
                "rms_r_db": -90.0 if muted else (hub.audio_rms_r_db if hub and self._capture_running else -90.0),
                "peak_l_db": -90.0 if muted else (hub.audio_peak_l_db if hub and self._capture_running else -90.0),
                "peak_r_db": -90.0 if muted else (hub.audio_peak_r_db if hub and self._capture_running else -90.0),
                "mic_connected": self.mic_bridge.connected,
                "mic_rms_l_db": self.mic_bridge.rms_l_db,
                "mic_rms_r_db": self.mic_bridge.rms_r_db,
                "desktop_connected": self.desktop_bridge.connected,
                "desktop_rms_l_db": self.desktop_bridge.rms_l_db,
                "desktop_rms_r_db": self.desktop_bridge.rms_r_db,
                "discord_connected": self.discord_bridge.connected,
                "discord_rms_l_db": self.discord_bridge.rms_l_db,
                "discord_rms_r_db": self.discord_bridge.rms_r_db,
                "discord_mic_connected": self.discord_audio.mic_connected,
            },
            "recording": {
                "active": rec_active or self._rec_paused,
                "paused": self._rec_paused,
                "mode": rec.mode if rec else self._rec_mode,
                "filename": Path(self._rec_final_path).name if self._rec_final_path else (Path(rec.output_path).name if rec and rec.output_path else ""),
                "path": self._rec_final_path or (rec.output_path if rec else ""),
                "duration_sec": round(rec_dur, 1),
                "size_bytes": rec_size,
                "fps": rec.fps if rec_active and rec else 0.0,
                "speed": rec.speed if rec_active and rec else 0.0,
                "bitrate_kbps": rec.bitrate_kbps if rec_active and rec else 0.0,
                "dropped_frames": (rec.dropped_frames + (rec.subscriber.dropped_clusters if rec.subscriber else 0)) if rec else 0,
                "error": rec.last_error if rec else "",
            },
            "streaming": streams_status,
            "compression": self.get_compression_status(),
            "stream_tools": self.get_stream_tools_state(),
            "chat": self.chat.get_state(msg_limit=40),
            "system": {
                "cpu_percent": round(cpu_pct, 1),
                "ram_used_mb": round(vm.used / (1024 * 1024), 1),
                "ram_total_mb": round(vm.total / (1024 * 1024), 1),
                "ram_percent": round(vm.percent, 1),
                "gpu": self._read_gpu_info(),
                "storage": self.get_storage_status(),
            },
        }

    def shutdown(self) -> None:
        logger.info("Shutting down MediaEngine gracefully...")
        self.chat.disconnect()
        self.cancel_compression()
        self.stop_capture()
        self.overlay_landscape.stop()
        self.overlay_portrait.stop()
        self.discord_audio.stop()
        self.discord_bridge.stop()
        self.mic_bridge.stop()
        self.desktop_bridge.stop()
        self.browser_renderer.stop_all()
