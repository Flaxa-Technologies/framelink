from __future__ import annotations

import logging
import math
import queue
import struct
import threading
import time
from dataclasses import dataclass, field
from typing import Callable

import numpy as np

logger = logging.getLogger("stream_studio.ebml")

CLUSTER_ID = 0x1F43B675
SEGMENT_ID = 0x18538067
SIMPLE_BLOCK_ID = 0xA3
TIMESTAMP_ID = 0xE7


def read_exact(stream, n: int) -> bytes:
    """Read exactly n bytes from a binary stream, returning b'' on clean EOF before n bytes."""
    chunks: list[bytes] = []
    remaining = n
    while remaining > 0:
        chunk = stream.read(remaining)
        if not chunk:
            return b""
        chunks.append(chunk)
        remaining -= len(chunk)
    return b"".join(chunks)


def read_ebml_vint(stream, mask_first: bool = True) -> tuple[int, bytes] | tuple[None, None]:
    first = stream.read(1)
    if not first:
        return None, None
    b0 = first[0]
    if b0 == 0:
        raise ValueError("Invalid EBML VINT leading zero byte")

    length = 1
    mask = 0x80
    while length <= 8 and not (b0 & mask):
        length += 1
        mask >>= 1

    rest = read_exact(stream, length - 1) if length > 1 else b""
    if len(rest) != length - 1:
        return None, None

    raw = first + rest
    val = (b0 & (mask - 1)) if mask_first else b0
    for b in rest:
        val = (val << 8) | b
    return val, raw


def parse_vint_from_buf(buf: bytes, pos: int, mask_first: bool = True) -> tuple[int, int]:
    b0 = buf[pos]
    length = 1
    mask = 0x80
    while length <= 8 and not (b0 & mask):
        length += 1
        mask >>= 1
    val = (b0 & (mask - 1)) if mask_first else b0
    for i in range(1, length):
        val = (val << 8) | buf[pos + i]
    return val, pos + length


def encode_ebml_vint_size(val: int) -> bytes:
    """Encode an unsigned integer as a minimal-length EBML VINT data size."""
    for length in range(1, 9):
        max_val = (1 << (7 * length)) - 2
        if val <= max_val:
            b = val.to_bytes(length, "big")
            first = b[0] | (0x80 >> (length - 1))
            return bytes([first]) + b[1:]
    raise ValueError(f"EBML VINT size too large: {val}")


def encode_ebml_uint(val: int) -> bytes:
    if val <= 0:
        return b"\x00"
    length = max(1, (val.bit_length() + 7) // 8)
    return val.to_bytes(length, "big")


def build_ebml_element(elem_id: int, payload: bytes) -> bytes:
    id_len = max(1, (elem_id.bit_length() + 7) // 8)
    return elem_id.to_bytes(id_len, "big") + encode_ebml_vint_size(len(payload)) + payload


def build_standby_cluster(cluster_ts_ms: int, jpeg_bytes: bytes, pcm_silence_chunks: int = 2) -> bytes:
    """Build a valid Matroska Cluster containing 1 video JPEG frame and silent PCM audio."""
    body = bytearray()
    body.extend(build_ebml_element(TIMESTAMP_ID, encode_ebml_uint(max(0, cluster_ts_ms))))
    if jpeg_bytes:
        # Track 1 (VINT 0x81), rel_ts=0 (2 bytes signed BE), flags=0x80 (keyframe)
        vblk = b"\x81\x00\x00\x80" + jpeg_bytes
        body.extend(build_ebml_element(SIMPLE_BLOCK_ID, vblk))
    # Track 2 (VINT 0x82): 1024 stereo S16LE samples = 4096 bytes (~21.33ms per packet)
    sil = b"\x00" * 4096
    for i in range(pcm_silence_chunks):
        rel = struct.pack(">h", i * 21)
        ablk = b"\x82" + rel + b"\x80" + sil
        body.extend(build_ebml_element(SIMPLE_BLOCK_ID, ablk))
    return build_ebml_element(CLUSTER_ID, bytes(body))


@dataclass
class Subscriber:
    name: str
    q: queue.Queue[bytes | None] = field(default_factory=lambda: queue.Queue(maxsize=600))
    dropped_clusters: int = 0
    active: bool = True

    def push(self, data: bytes) -> None:
        if not self.active:
            return
        try:
            self.q.put_nowait(data)
        except queue.Full:
            try:
                self.q.get_nowait()
                self.dropped_clusters += 1
            except queue.Empty:
                pass
            try:
                self.q.put_nowait(data)
            except queue.Full:
                self.dropped_clusters += 1

    def close(self) -> None:
        self.active = False
        try:
            self.q.put_nowait(None)
        except queue.Full:
            try:
                self.q.get_nowait()
            except queue.Empty:
                pass
            try:
                self.q.put_nowait(None)
            except queue.Full:
                pass


class MatroskaIngestHub:
    """
    Reads a single FFmpeg Matroska stream (MJPEG video + PCM S16LE audio),
    parses deterministic EBML Clusters, extracts live JPEG preview frames and
    audio dBFS levels, and fans out intact Matroska Clusters to subscribers.

    Supports seamless source re-attachment across USB capture refreshes/replugs:
    subscribers stay alive while a standby heartbeat keeps timestamps monotonic
    so active livestreams and recordings NEVER drop on capture card refresh.
    """

    def __init__(self, on_eof: Callable[[], None] | None = None) -> None:
        self._lock = threading.Lock()
        self._header_bytes: bytes = b""
        self._header_ready = threading.Event()
        self._subscribers: dict[str, Subscriber] = {}
        self._latest_jpeg: bytes = b""
        self._jpeg_seq: int = 0
        self._jpeg_cond = threading.Condition()

        self._running = False
        self._source_gen: int = 0
        self._source_attached = False
        self._thread: threading.Thread | None = None
        self._keepalive_thread: threading.Thread | None = None
        self._on_eof = on_eof
        self._seen_valid_jpeg = False

        # Monotonic timestamp continuity across source reconnects
        self._ts_offset_ms: int | None = None
        self._last_emitted_ts_ms: int = 0
        self._last_cluster_wall: float = 0.0

        # Live HDMI audio gain / mute applied in real time before fanning out
        self.audio_muted: bool = False
        self.audio_volume: float = 1.0

        # Telemetry
        self.video_frames: int = 0
        self.audio_packets: int = 0
        self.capture_fps: float = 0.0
        self.last_cluster_ts_ms: int = 0
        self.last_video_rel_ms: int = 0
        self.last_audio_rel_ms: int = 0
        self.av_sync_diff_ms: float = 0.0
        self.audio_rms_l_db: float = -90.0
        self.audio_rms_r_db: float = -90.0
        self.audio_peak_l_db: float = -90.0
        self.audio_peak_r_db: float = -90.0
        self.bytes_received: int = 0

        self._fps_window_frames = 0
        self._fps_window_start = time.monotonic()

    def start(self, stdout_stream) -> None:
        """Start hub fresh or seamlessly attach a new capture stdout stream while preserving subscribers."""
        with self._lock:
            is_reattach = self._running and bool(self._header_bytes)
            self._running = True
            self._source_gen += 1
            gen = self._source_gen
            self._source_attached = True
            if not is_reattach:
                self._header_bytes = b""
                self._header_ready.clear()
                self._seen_valid_jpeg = False
                self._ts_offset_ms = 0
                self._last_emitted_ts_ms = 0
                self.video_frames = 0
                self.audio_packets = 0
                self.capture_fps = 0.0
                self.bytes_received = 0
            else:
                # Re-sync timestamps seamlessly on the first cluster from the new capture process
                self._ts_offset_ms = None
                self._seen_valid_jpeg = False
            self._fps_window_frames = 0
            self._fps_window_start = time.monotonic()

        self._thread = threading.Thread(
            target=self._reader_loop,
            args=(stdout_stream, gen, is_reattach),
            daemon=True,
            name=f"ebml-ingest-hub-{gen}",
        )
        self._thread.start()

        if self._keepalive_thread is None or not self._keepalive_thread.is_alive():
            self._keepalive_thread = threading.Thread(
                target=self._keepalive_loop,
                daemon=True,
                name="ebml-standby-keepalive",
            )
            self._keepalive_thread.start()

    def detach_source(self) -> None:
        """Detach current capture pipe without closing subscribers (used for stream-safe capture refresh)."""
        with self._lock:
            self._source_gen += 1
            self._source_attached = False
            self.capture_fps = 0.0

    def has_subscribers(self) -> bool:
        with self._lock:
            return bool(self._subscribers)

    def stop(self) -> None:
        with self._lock:
            self._running = False
            self._source_attached = False
            self._source_gen += 1
            subs = list(self._subscribers.values())
            self._subscribers.clear()
        for sub in subs:
            sub.close()
        with self._jpeg_cond:
            self._jpeg_cond.notify_all()

    def wait_header(self, timeout: float = 5.0) -> bool:
        return self._header_ready.wait(timeout=timeout)

    def wait_reattach_ready(self, timeout: float = 5.0) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self._seen_valid_jpeg:
                return True
            time.sleep(0.05)
        return self._seen_valid_jpeg

    def subscribe(self, name: str) -> Subscriber:
        if not self._header_ready.wait(timeout=5.0):
            raise RuntimeError("Capture header not ready within timeout")
        sub = Subscriber(name=name)
        with self._lock:
            sub.push(self._header_bytes)
            self._subscribers[name] = sub
        return sub

    def unsubscribe(self, name: str) -> None:
        with self._lock:
            sub = self._subscribers.pop(name, None)
        if sub is not None:
            sub.close()

    def get_latest_jpeg(self, last_seq: int = 0, timeout: float = 1.0) -> tuple[int, bytes]:
        with self._jpeg_cond:
            if self._jpeg_seq == last_seq and self._running:
                self._jpeg_cond.wait(timeout=timeout)
            return self._jpeg_seq, self._latest_jpeg

    def _keepalive_loop(self) -> None:
        """While capture source is detached/reconnecting, feed monotonic standby clusters to active subscribers."""
        while self._running:
            time.sleep(0.05)
            with self._lock:
                if not self._running:
                    break
                if self._source_attached and (time.monotonic() - self._last_cluster_wall < 0.8):
                    continue
                if not self._subscribers or not self._header_bytes:
                    continue
                next_ts = self._last_emitted_ts_ms + 50
                self._last_emitted_ts_ms = next_ts
                self.last_cluster_ts_ms = next_ts
                subs = list(self._subscribers.values())
                jpeg = self._latest_jpeg
            if subs and jpeg:
                cluster = build_standby_cluster(next_ts, jpeg, pcm_silence_chunks=2)
                for sub in subs:
                    sub.push(cluster)

    def _reader_loop(self, stream, gen: int, is_reattach: bool) -> None:
        header_buf = bytearray()
        in_segment = False
        header_finalized = False

        try:
            while self._running and self._source_gen == gen:
                eid, raw_eid = read_ebml_vint(stream, mask_first=False)
                if eid is None or raw_eid is None:
                    break
                size, raw_size = read_ebml_vint(stream, mask_first=True)
                if size is None or raw_size is None:
                    break

                elem_hdr = raw_eid + raw_size
                self.bytes_received += len(elem_hdr)

                if eid == SEGMENT_ID and not in_segment:
                    in_segment = True
                    if not is_reattach:
                        header_buf.extend(elem_hdr)
                    continue

                payload = read_exact(stream, size)
                if len(payload) != size:
                    break
                self.bytes_received += size

                if not header_finalized:
                    if eid == CLUSTER_ID:
                        if not is_reattach:
                            with self._lock:
                                self._header_bytes = bytes(header_buf)
                            self._header_ready.set()
                        header_finalized = True
                        self._handle_cluster(elem_hdr + payload, payload, gen)
                    else:
                        if not is_reattach:
                            header_buf.extend(elem_hdr)
                            header_buf.extend(payload)
                else:
                    if eid == CLUSTER_ID:
                        self._handle_cluster(elem_hdr + payload, payload, gen)
        except Exception as exc:
            if self._running and self._source_gen == gen:
                logger.exception("EBML reader loop error: %s", exc)
        finally:
            if not is_reattach:
                self._header_ready.set()
            should_notify = False
            with self._lock:
                if self._running and self._source_gen == gen:
                    self._source_attached = False
                    should_notify = True
            if should_notify and self._on_eof is not None:
                self._on_eof()

    def _handle_cluster(self, full_cluster: bytes, payload: bytes, gen: int) -> None:
        # 1. Parse cluster timestamp, extract preview JPEG, audio levels, and rewrite if needed
        cpos = 0
        plen = len(payload)
        raw_cluster_ts = self.last_cluster_ts_ms
        ts_span: tuple[int, int] | None = None
        pcm_chunks: list[bytes] = []
        audio_block_spans: list[tuple[int, int]] = []
        last_v_ts: int | None = None
        last_a_ts: int | None = None
        cluster_has_valid_jpeg = False

        while cpos < plen:
            ceid, cpos2 = parse_vint_from_buf(payload, cpos, mask_first=False)
            if cpos2 >= plen:
                break
            csize, cpos3 = parse_vint_from_buf(payload, cpos2, mask_first=True)
            cend = cpos3 + csize
            if cend > plen:
                break

            if ceid == TIMESTAMP_ID and csize > 0:
                raw_cluster_ts = int.from_bytes(payload[cpos3:cend], "big")
                ts_span = (cpos, cend)
            elif ceid == SIMPLE_BLOCK_ID and csize >= 4:
                track_num, bpos = parse_vint_from_buf(payload, cpos3, mask_first=True)
                if bpos + 3 <= cend:
                    rel_ts = struct.unpack(">h", payload[bpos : bpos + 2])[0]
                    data_start = bpos + 3
                    block_data = payload[data_start:cend]
                    if track_num == 1:
                        last_v_ts = raw_cluster_ts + rel_ts
                        if len(block_data) > 4 and block_data[0] == 0xFF and block_data[1] == 0xD8:
                            cluster_has_valid_jpeg = True
                            self._seen_valid_jpeg = True
                            self.video_frames += 1
                            self._fps_window_frames += 1
                            with self._jpeg_cond:
                                self._latest_jpeg = block_data
                                self._jpeg_seq += 1
                                self._jpeg_cond.notify_all()
                    elif track_num == 2:
                        last_a_ts = raw_cluster_ts + rel_ts
                        self.audio_packets += 1
                        pcm_chunks.append(block_data)
                        audio_block_spans.append((data_start, cend))
            cpos = cend

        # Drop initial UVC warmup clusters until the first valid JPEG frame arrives
        if not self._seen_valid_jpeg and not cluster_has_valid_jpeg:
            return

        # 2. Compute monotonic cluster timestamp across capture refreshes & apply live HDMI audio mute/gain
        with self._lock:
            if self._source_gen != gen:
                return
            if self._ts_offset_ms is None:
                self._ts_offset_ms = (self._last_emitted_ts_ms + 33) - raw_cluster_ts
            rebased_ts = max(0, raw_cluster_ts + self._ts_offset_ms)
            if self._last_emitted_ts_ms > 0 and rebased_ts <= self._last_emitted_ts_ms:
                rebased_ts = self._last_emitted_ts_ms + 1
            self._last_emitted_ts_ms = rebased_ts
            self.last_cluster_ts_ms = rebased_ts
            self._last_cluster_wall = time.monotonic()
            subs = list(self._subscribers.values())

        muted = self.audio_muted
        vol = max(0.0, min(2.0, float(self.audio_volume)))
        need_audio_mod = bool(audio_block_spans) and (muted or abs(vol - 1.0) > 1e-3)
        need_ts_mod = ts_span is not None and rebased_ts != raw_cluster_ts

        out_cluster = full_cluster
        if subs and (need_audio_mod or need_ts_mod):
            mod_payload = bytearray(payload)
            if need_audio_mod:
                for ds, de in audio_block_spans:
                    blen = de - ds
                    if muted:
                        mod_payload[ds:de] = b"\x00" * blen
                    else:
                        usable = blen - (blen % 2)
                        if usable > 0:
                            arr = np.frombuffer(payload[ds : ds + usable], dtype=np.int16).astype(np.float32)
                            scaled = np.clip(arr * vol, -32768.0, 32767.0).astype(np.int16).tobytes()
                            mod_payload[ds : ds + usable] = scaled
            if need_ts_mod and ts_span is not None:
                ts_elem = build_ebml_element(TIMESTAMP_ID, encode_ebml_uint(rebased_ts))
                mod_payload[ts_span[0] : ts_span[1]] = ts_elem
            out_cluster = build_ebml_element(CLUSTER_ID, bytes(mod_payload))

        # 3. Fan out intact Cluster to all subscribers
        for sub in subs:
            sub.push(out_cluster)

        if last_v_ts is not None:
            self.last_video_rel_ms = last_v_ts
        if last_a_ts is not None:
            self.last_audio_rel_ms = last_a_ts
        if last_v_ts is not None and last_a_ts is not None:
            self.av_sync_diff_ms = float(last_a_ts - last_v_ts)

        now = time.monotonic()
        elapsed = now - self._fps_window_start
        if elapsed >= 0.5:
            self.capture_fps = round(self._fps_window_frames / elapsed, 2)
            self._fps_window_frames = 0
            self._fps_window_start = now

        if pcm_chunks:
            self._update_audio_levels(b"".join(pcm_chunks))

    def _update_audio_levels(self, pcm_bytes: bytes) -> None:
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

        self.audio_rms_l_db = round(20.0 * math.log10(max(rms_l, 1e-5)), 1)
        self.audio_rms_r_db = round(20.0 * math.log10(max(rms_r, 1e-5)), 1)
        self.audio_peak_l_db = round(20.0 * math.log10(max(peak_l, 1e-5)), 1)
        self.audio_peak_r_db = round(20.0 * math.log10(max(peak_r, 1e-5)), 1)
