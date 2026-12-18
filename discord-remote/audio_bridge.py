#!/usr/bin/env python3
"""
AudioRelay-grade ultra-low-latency 48 kHz stereo S16LE audio engine inside framelink-discord.
Uses direct C `libpulse-simple.so.0` (`pa_simple_read` / `pa_simple_write`) — ZERO subprocesses,
ZERO 64 KB Linux pipe queues, ZERO latency drift!

  - 5 ms unfragmented UDP frames (960 bytes PCM + 8-byte header = 968 bytes, < 1500 MTU!)
  - UDP :8098 (OUT): Direct `discord_out.monitor` -> Windows Headphones (5 ms fragsize)
  - UDP :8099 (IN):  Direct Windows Mic -> `discord_mic_sink` (10 ms tlength, 5 ms minreq)
  - TCP :8096 (OUT): Loopback feed for FrameLink Ubuntu recording/streaming AudioStreamBridge
  - TCP :8097 (IN):  Loopback fallback for mic input
"""
import collections
import ctypes
import socket
import struct
import threading
import time

FRAME_BYTES = 960  # 5 ms @ 48 kHz stereo S16LE (240 frames * 4 bytes) -> 1 unfragmented Ethernet frame
SILENCE = b"\x00" * FRAME_BYTES

PA_STREAM_PLAYBACK = 1
PA_STREAM_RECORD = 2
PA_SAMPLE_S16LE = 3


class pa_sample_spec(ctypes.Structure):
    _fields_ = [
        ("format", ctypes.c_int),
        ("rate", ctypes.c_uint32),
        ("channels", ctypes.c_uint8),
    ]


class pa_buffer_attr(ctypes.Structure):
    _fields_ = [
        ("maxlength", ctypes.c_uint32),
        ("tlength", ctypes.c_uint32),
        ("prebuf", ctypes.c_uint32),
        ("minreq", ctypes.c_uint32),
        ("fragsize", ctypes.c_uint32),
    ]


_pa = ctypes.CDLL("libpulse-simple.so.0")
_pa.pa_simple_new.argtypes = [
    ctypes.c_char_p,
    ctypes.c_char_p,
    ctypes.c_int,
    ctypes.c_char_p,
    ctypes.c_char_p,
    ctypes.POINTER(pa_sample_spec),
    ctypes.c_void_p,
    ctypes.POINTER(pa_buffer_attr),
    ctypes.POINTER(ctypes.c_int),
]
_pa.pa_simple_new.restype = ctypes.c_void_p
_pa.pa_simple_read.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_int)]
_pa.pa_simple_read.restype = ctypes.c_int
_pa.pa_simple_write.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_int)]
_pa.pa_simple_write.restype = ctypes.c_int
_pa.pa_simple_free.argtypes = [ctypes.c_void_p]
_pa.pa_simple_free.restype = None


def run_speaker_bridge(tcp_port: int = 8096, udp_port: int = 8098) -> None:
    tcp_clients: list[socket.socket] = []
    tcp_lock = threading.Lock()

    udp_subs: dict[tuple[str, int], float] = {}
    udp_lock = threading.Lock()

    tcp_srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    tcp_srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    tcp_srv.bind(("0.0.0.0", tcp_port))
    tcp_srv.listen(4)

    def tcp_accept() -> None:
        while True:
            try:
                conn, _ = tcp_srv.accept()
                conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                conn.settimeout(1.0)
                with tcp_lock:
                    tcp_clients.append(conn)
            except OSError:
                time.sleep(0.5)

    udp_sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    udp_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    try:
        udp_sock.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 262144)
    except OSError:
        pass
    udp_sock.bind(("0.0.0.0", udp_port))

    def udp_rx_subs() -> None:
        while True:
            try:
                pkt, addr = udp_sock.recvfrom(64)
                if pkt.startswith(b"FLSUB"):
                    with udp_lock:
                        udp_subs[addr] = time.monotonic()
                    try:
                        udp_sock.sendto(b"FLACK", addr)
                    except OSError:
                        pass
                elif pkt.startswith(b"FLBYE"):
                    with udp_lock:
                        udp_subs.pop(addr, None)
            except OSError:
                time.sleep(0.05)

    threading.Thread(target=tcp_accept, daemon=True, name="dc-spk-tcp").start()
    threading.Thread(target=udp_rx_subs, daemon=True, name="dc-spk-udp-sub").start()

    ss = pa_sample_spec(PA_SAMPLE_S16LE, 48000, 2)
    attr = pa_buffer_attr(3840, 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, FRAME_BYTES)
    buf = ctypes.create_string_buffer(FRAME_BYTES)
    err = ctypes.c_int(0)
    seq = 0

    while True:
        pa_hdl = _pa.pa_simple_new(
            None,
            b"FrameLink-Discord-Out",
            PA_STREAM_RECORD,
            b"discord_out.monitor",
            b"Discord Speaker Capture",
            ctypes.byref(ss),
            None,
            ctypes.byref(attr),
            ctypes.byref(err),
        )
        if not pa_hdl:
            time.sleep(0.5)
            continue

        tcp_batch = bytearray()
        try:
            while True:
                if _pa.pa_simple_read(pa_hdl, buf, FRAME_BYTES, ctypes.byref(err)) < 0:
                    break
                data = buf.raw

                # Instant 5 ms UDP fan-out to Windows headphones
                now = time.monotonic()
                with udp_lock:
                    stale = [a for a, ts in udp_subs.items() if now - ts > 6.0]
                    for a in stale:
                        udp_subs.pop(a, None)
                    targets = list(udp_subs.keys())

                if targets:
                    datagram = b"FLAU" + struct.pack("<I", seq & 0xFFFFFFFF) + data
                    for addr in targets:
                        try:
                            udp_sock.sendto(datagram, addr)
                        except OSError:
                            pass
                seq += 1

                # Batch 4x5ms = 20ms (3840 bytes) to local Ubuntu recording/streaming TCP mixer
                tcp_batch.extend(data)
                if len(tcp_batch) >= 3840:
                    chunk20 = bytes(tcp_batch[:3840])
                    del tcp_batch[:3840]
                    with tcp_lock:
                        if tcp_clients:
                            dead: list[socket.socket] = []
                            for c in tcp_clients:
                                try:
                                    c.sendall(chunk20)
                                except OSError:
                                    dead.append(c)
                            for d in dead:
                                try:
                                    d.close()
                                except OSError:
                                    pass
                                if d in tcp_clients:
                                    tcp_clients.remove(d)
        finally:
            _pa.pa_simple_free(pa_hdl)
            time.sleep(0.3)


def run_mic_bridge(tcp_port: int = 8097, udp_port: int = 8099) -> None:
    # Tight 25 ms max ring (5 x 5 ms) — paced directly by pa_simple_write (ZERO 64 KB pipe!)
    ring: collections.deque[bytes] = collections.deque(maxlen=5)
    ring_lock = threading.Lock()

    def push_pcm(pcm: bytes) -> None:
        pos = 0
        n = len(pcm)
        with ring_lock:
            while pos + FRAME_BYTES <= n:
                ring.append(pcm[pos : pos + FRAME_BYTES])
                pos += FRAME_BYTES

    udp_sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    udp_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    try:
        udp_sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 262144)
    except OSError:
        pass
    udp_sock.bind(("0.0.0.0", udp_port))

    def udp_mic_rx() -> None:
        last_ack: dict[tuple[str, int], float] = {}
        while True:
            try:
                pkt, addr = udp_sock.recvfrom(4096)
                if len(pkt) >= 8 and pkt[:4] == b"FLMC":
                    pcm = pkt[8:]
                    if pcm:
                        push_pcm(pcm)
                    now = time.monotonic()
                    if now - last_ack.get(addr, 0.0) >= 0.8:
                        last_ack[addr] = now
                        try:
                            udp_sock.sendto(b"FLMACK", addr)
                        except OSError:
                            pass
            except OSError:
                time.sleep(0.05)

    tcp_srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    tcp_srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    tcp_srv.bind(("0.0.0.0", tcp_port))
    tcp_srv.listen(2)

    def tcp_mic_rx() -> None:
        while True:
            try:
                conn, _ = tcp_srv.accept()
                conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                conn.settimeout(2.0)
                buf = bytearray()
                try:
                    while True:
                        chunk = conn.recv(4096)
                        if not chunk:
                            break
                        buf.extend(chunk)
                        usable = (len(buf) // FRAME_BYTES) * FRAME_BYTES
                        if usable > 0:
                            push_pcm(bytes(buf[:usable]))
                            del buf[:usable]
                except OSError:
                    pass
                finally:
                    try:
                        conn.close()
                    except OSError:
                        pass
            except OSError:
                time.sleep(0.5)

    threading.Thread(target=udp_mic_rx, daemon=True, name="dc-mic-udp").start()
    threading.Thread(target=tcp_mic_rx, daemon=True, name="dc-mic-tcp").start()

    ss = pa_sample_spec(PA_SAMPLE_S16LE, 48000, 2)
    # 10 ms target latency (`tlength=1920`), 5 ms `minreq=960`, 5 ms `prebuf=960`
    attr = pa_buffer_attr(3840, FRAME_BYTES * 2, FRAME_BYTES, FRAME_BYTES, 0xFFFFFFFF)
    err = ctypes.c_int(0)

    while True:
        pa_hdl = _pa.pa_simple_new(
            None,
            b"FrameLink-Discord-Mic",
            PA_STREAM_PLAYBACK,
            b"discord_mic_sink",
            b"Windows Mic Input",
            ctypes.byref(ss),
            None,
            ctypes.byref(attr),
            ctypes.byref(err),
        )
        if not pa_hdl:
            time.sleep(0.5)
            continue

        try:
            while True:
                pkt = None
                with ring_lock:
                    if ring:
                        pkt = ring.popleft()
                if pkt is None:
                    pkt = SILENCE
                # Blocks at exact PulseAudio hardware/null-sink rate — impossible to build pipe lag!
                if _pa.pa_simple_write(pa_hdl, pkt, FRAME_BYTES, ctypes.byref(err)) < 0:
                    break
        finally:
            _pa.pa_simple_free(pa_hdl)
            time.sleep(0.3)


if __name__ == "__main__":
    t1 = threading.Thread(target=run_speaker_bridge, args=(8096, 8098), daemon=True)
    t2 = threading.Thread(target=run_mic_bridge, args=(8097, 8099), daemon=True)
    t1.start()
    t2.start()
    while True:
        time.sleep(30)
