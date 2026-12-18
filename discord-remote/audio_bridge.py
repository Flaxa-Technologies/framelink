#!/usr/bin/env python3
"""
Ultra-lightweight 48 kHz stereo S16LE TCP audio bridge inside framelink-discord:
  - Port 8096 (OUT): Streams Discord's virtual speaker (`discord_out.monitor`) to FrameLink backend.
  - Port 8097 (IN):  Receives Windows Mic PCM from FrameLink backend and plays it into `discord_mic_sink`
                     (remapped to real non-monitor PulseAudio source `discord_mic` for Chromium/Discord).
"""
import os
import queue
import socket
import subprocess
import threading
import time

CHUNK_BYTES = 3840  # 20 ms @ 48 kHz, stereo, 16-bit signed LE
SILENCE = b"\x00" * CHUNK_BYTES


def run_speaker_bridge(port: int = 8096) -> None:
    clients: list[socket.socket] = []
    lock = threading.Lock()

    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("0.0.0.0", port))
    srv.listen(4)

    def accept_loop() -> None:
        while True:
            try:
                conn, _ = srv.accept()
                conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                conn.settimeout(1.0)
                with lock:
                    clients.append(conn)
            except OSError:
                time.sleep(0.5)

    threading.Thread(target=accept_loop, daemon=True, name="discord-spk-accept").start()

    while True:
        proc = None
        try:
            proc = subprocess.Popen(
                [
                    "parec",
                    "-d",
                    "discord_out.monitor",
                    "--format=s16le",
                    "--rate=48000",
                    "--channels=2",
                    "--latency-msec=20",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            assert proc.stdout is not None
            while True:
                data = proc.stdout.read(CHUNK_BYTES)
                if not data:
                    break
                with lock:
                    if not clients:
                        continue
                    dead: list[socket.socket] = []
                    for c in clients:
                        try:
                            c.sendall(data)
                        except OSError:
                            dead.append(c)
                    for d in dead:
                        try:
                            d.close()
                        except OSError:
                            pass
                        if d in clients:
                            clients.remove(d)
        except Exception:
            time.sleep(1.0)
        finally:
            if proc and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
            time.sleep(0.5)


def run_mic_bridge(port: int = 8097) -> None:
    in_q: queue.Queue[bytes] = queue.Queue(maxsize=12)

    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("0.0.0.0", port))
    srv.listen(2)

    def accept_loop() -> None:
        while True:
            try:
                conn, _ = srv.accept()
                conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                conn.settimeout(2.0)
                buf = bytearray()
                try:
                    while True:
                        chunk = conn.recv(4096)
                        if not chunk:
                            break
                        buf.extend(chunk)
                        while len(buf) >= CHUNK_BYTES:
                            pkt = bytes(buf[:CHUNK_BYTES])
                            del buf[:CHUNK_BYTES]
                            if in_q.full():
                                try:
                                    in_q.get_nowait()
                                except queue.Empty:
                                    pass
                            try:
                                in_q.put_nowait(pkt)
                            except queue.Full:
                                pass
                except OSError:
                    pass
                finally:
                    try:
                        conn.close()
                    except OSError:
                        pass
            except OSError:
                time.sleep(0.5)

    threading.Thread(target=accept_loop, daemon=True, name="discord-mic-accept").start()

    while True:
        proc = None
        try:
            proc = subprocess.Popen(
                [
                    "pacat",
                    "-p",
                    "-d",
                    "discord_mic_sink",
                    "--format=s16le",
                    "--rate=48000",
                    "--channels=2",
                    "--latency-msec=20",
                ],
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            assert proc.stdin is not None
            while proc.poll() is None:
                try:
                    pkt = in_q.get(timeout=0.025)
                except queue.Empty:
                    pkt = SILENCE
                proc.stdin.write(pkt)
                proc.stdin.flush()
        except Exception:
            time.sleep(1.0)
        finally:
            if proc and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
            time.sleep(0.5)


if __name__ == "__main__":
    t1 = threading.Thread(target=run_speaker_bridge, args=(8096,), daemon=True)
    t2 = threading.Thread(target=run_mic_bridge, args=(8097,), daemon=True)
    t1.start()
    t2.start()
    while True:
        time.sleep(30)
