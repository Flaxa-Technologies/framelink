from __future__ import annotations

import logging
import math
import queue
import socket
import threading
import time
from typing import Optional

import numpy as np

logger = logging.getLogger("stream_studio.audio_bridge")

# 20ms @ 48000 Hz stereo S16LE = 960 frames * 4 bytes = 3840 bytes
CHUNK_BYTES = 3840
CHUNK_SEC = 0.020
SILENCE_CHUNK = b"\x00" * CHUNK_BYTES


class AudioStreamBridge:
    """
    Receives live 48 kHz stereo S16LE PCM frames over WebSocket from the Windows client
    and serves a continuous, non-blocking TCP raw PCM stream for FFmpeg consumers.
    When the Windows client is disconnected or paused, outputs clean silence so FFmpeg
    never stalls or drops A/V sync.
    """

    def __init__(self, name: str) -> None:
        self.name = name
        self._lock = threading.Lock()
        self._q: queue.Queue[bytes] = queue.Queue(maxsize=100)  # ~2s max jitter buffer
        self._partial = bytearray()
        self._connected = False
        self._last_rx = 0.0
        self.muted: bool = False
        self.volume: float = 1.0

        self.rms_l_db: float = -90.0
        self.rms_r_db: float = -90.0
        self.peak_l_db: float = -90.0
        self.peak_r_db: float = -90.0

        self._srv_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._srv_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._srv_sock.bind(("127.0.0.1", 0))
        self._srv_sock.listen(4)
        self._srv_sock.settimeout(1.0)
        self.port: int = self._srv_sock.getsockname()[1]

        self._running = True
        self._accept_thread = threading.Thread(
            target=self._accept_loop, daemon=True, name=f"audio-bridge-{name}"
        )
        self._accept_thread.start()

    @property
    def connected(self) -> bool:
        return self._connected and (time.monotonic() - self._last_rx < 2.0)

    def set_connected(self, val: bool) -> None:
        self._connected = val
        if not val:
            self.rms_l_db = -90.0
            self.rms_r_db = -90.0
            self.peak_l_db = -90.0
            self.peak_r_db = -90.0

    def push_pcm(self, pcm_bytes: bytes) -> None:
        if not pcm_bytes:
            return
        self._connected = True
        self._last_rx = time.monotonic()
        self._update_levels(pcm_bytes)

        with self._lock:
            self._partial.extend(pcm_bytes)
            while len(self._partial) >= CHUNK_BYTES:
                blk = bytes(self._partial[:CHUNK_BYTES])
                del self._partial[:CHUNK_BYTES]
                try:
                    self._q.put_nowait(blk)
                except queue.Full:
                    try:
                        self._q.get_nowait()
                    except queue.Empty:
                        pass
                    try:
                        self._q.put_nowait(blk)
                    except queue.Full:
                        pass

    def _update_levels(self, pcm_bytes: bytes) -> None:
        usable = len(pcm_bytes) - (len(pcm_bytes) % 4)
        if usable < 4:
            return
        samples = np.frombuffer(pcm_bytes[:usable], dtype=np.int16).reshape(-1, 2).astype(np.float32)
        left = samples[:, 0] / 32768.0
        right = samples[:, 1] / 32768.0
        rms_l = float(np.sqrt(np.mean(left * left)))
        rms_r = float(np.sqrt(np.mean(right * right)))
        peak_l = float(np.max(np.abs(left)))
        peak_r = float(np.max(np.abs(right)))
        self.rms_l_db = round(20.0 * math.log10(max(rms_l, 1e-5)), 1)
        self.rms_r_db = round(20.0 * math.log10(max(rms_r, 1e-5)), 1)
        self.peak_l_db = round(20.0 * math.log10(max(peak_l, 1e-5)), 1)
        self.peak_r_db = round(20.0 * math.log10(max(peak_r, 1e-5)), 1)

    def _accept_loop(self) -> None:
        while self._running:
            try:
                conn, _ = self._srv_sock.accept()
                t = threading.Thread(
                    target=self._client_writer, args=(conn,), daemon=True, name=f"audio-feed-{self.name}"
                )
                t.start()
            except socket.timeout:
                continue
            except OSError:
                break

    def _client_writer(self, conn: socket.socket) -> None:
        conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        next_tick = time.monotonic()
        try:
            while self._running:
                now = time.monotonic()
                if now < next_tick:
                    time.sleep(next_tick - now)
                next_tick += CHUNK_SEC

                # Catch up if OS scheduling slipped slightly
                if time.monotonic() - next_tick > 0.2:
                    next_tick = time.monotonic()

                try:
                    blk = self._q.get_nowait()
                except queue.Empty:
                    blk = SILENCE_CHUNK
                if self.muted:
                    blk = SILENCE_CHUNK
                elif abs(self.volume - 1.0) > 1e-3 and blk is not SILENCE_CHUNK:
                    arr = np.frombuffer(blk, dtype=np.int16).astype(np.float32)
                    blk = np.clip(arr * max(0.0, min(2.0, float(self.volume))), -32768.0, 32767.0).astype(np.int16).tobytes()
                conn.sendall(blk)
        except OSError:
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def stop(self) -> None:
        self._running = False
        try:
            self._srv_sock.close()
        except OSError:
            pass
