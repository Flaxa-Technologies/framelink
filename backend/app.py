from __future__ import annotations

import asyncio
import json as _json
import logging
import os
import queue
import shutil
import signal
import struct
import subprocess
import sys
import threading
import time
import urllib.request
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any

from fastapi import FastAPI, File, HTTPException, Query, UploadFile, WebSocket, WebSocketDisconnect
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, Response, StreamingResponse
from fastapi.staticfiles import StaticFiles

from .config import ASSETS_DIR, BASE_DIR, LOGS_DIR, RECORDINGS_DIR, ensure_dirs
from .ebml_mux import (
    CLUSTER_ID,
    SEGMENT_ID,
    SIMPLE_BLOCK_ID,
    TIMESTAMP_ID,
    parse_vint_from_buf,
    read_ebml_vint,
    read_exact,
)
from .media_engine import MediaEngine, probe_media_file

ensure_dirs()

logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(name)s: %(message)s",
    handlers=[
        logging.StreamHandler(),
        logging.FileHandler(LOGS_DIR / "stream_studio.log", encoding="utf-8"),
    ],
)
logger = logging.getLogger("stream_studio.app")

engine = MediaEngine()


@asynccontextmanager
async def lifespan(app: FastAPI):
    if engine.config.get("capture", {}).get("auto_start", True):
        engine.start_capture_auto()
    yield
    engine.shutdown()


SERVER_VERSION = "1.9.0"
GITHUB_RELEASES_API = "https://api.github.com/repos/Flaxa-Technologies/framelink/releases/latest"

app = FastAPI(title="FrameLink", version=SERVER_VERSION, lifespan=lifespan)

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["*"],
    allow_headers=["*"],
)


@app.get("/api/health")
def health() -> dict[str, Any]:
    return {"ok": True, "product": "FrameLink", "version": SERVER_VERSION, "capture_running": engine.get_status()["capture"]["running"]}


@app.get("/api/discord/status")
def discord_status(port: int = Query(default=8095, ge=1024, le=65535)) -> dict[str, Any]:
    import socket as _sock
    running = False
    try:
        with _sock.create_connection(("127.0.0.1", port), timeout=0.4):
            running = True
    except OSError:
        running = False
    return {"running": running, "port": port}


@app.post("/api/discord/restart")
def discord_restart() -> dict[str, Any]:
    try:
        res = subprocess.run(["docker", "restart", "framelink-discord"], capture_output=True, text=True, timeout=20)
        if res.returncode != 0:
            raise HTTPException(status_code=500, detail=(res.stderr or "Failed to restart remote Discord container").strip())
        return {"ok": True}
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail="Docker not installed on capture server") from exc


@app.get("/download/FrameLinkSetup.exe")
def download_windows_installer() -> FileResponse:
    exe_path = BASE_DIR / "native-client-rust" / "target" / "x86_64-pc-windows-gnu" / "release" / "FrameLinkSetup.exe"
    if not exe_path.exists():
        raise HTTPException(status_code=404, detail="Windows installer binary not built yet")
    return FileResponse(
        path=str(exe_path),
        filename="FrameLinkSetup.exe",
        media_type="application/vnd.microsoft.portable-executable",
    )


@app.get("/download/FrameLink.exe")
@app.get("/download/StreamStudio.exe")
def download_windows_client() -> FileResponse:
    rel_dir = BASE_DIR / "native-client-rust" / "target" / "x86_64-pc-windows-gnu" / "release"
    exe_path = rel_dir / "FrameLink.exe"
    if not exe_path.exists():
        exe_path = rel_dir / "StreamStudio.exe"
    if not exe_path.exists():
        raise HTTPException(status_code=404, detail="Windows client binary not built yet")
    return FileResponse(
        path=str(exe_path),
        filename="FrameLink.exe",
        media_type="application/vnd.microsoft.portable-executable",
    )


@app.get("/api/devices")
def get_devices() -> dict[str, Any]:
    return engine.get_devices()


@app.get("/api/status")
def get_status() -> dict[str, Any]:
    return engine.get_status()


@app.get("/api/config")
def get_config() -> dict[str, Any]:
    return engine.get_public_config()


@app.put("/api/config")
def put_config(payload: dict[str, Any]) -> dict[str, Any]:
    return engine.update_config(payload)


@app.post("/api/capture/start")
def start_capture() -> dict[str, Any]:
    try:
        return engine.start_capture()
    except Exception as exc:
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/api/capture/stop")
def stop_capture() -> dict[str, Any]:
    return engine.stop_capture()


@app.post("/api/capture/refresh")
def refresh_capture() -> dict[str, Any]:
    try:
        return engine.refresh_capture()
    except Exception as exc:
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/api/recording/start")
def start_recording(
    mode: str | None = Query(default=None),
    scene_id: str | None = Query(default=None),
    orientation: str = Query(default="landscape"),
) -> dict[str, Any]:
    try:
        return engine.start_recording(mode=mode, scene_id=scene_id, orientation=orientation)
    except Exception as exc:
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/api/recording/pause")
def pause_recording() -> dict[str, Any]:
    return engine.pause_recording()


@app.post("/api/recording/resume")
def resume_recording() -> dict[str, Any]:
    return engine.resume_recording()


@app.post("/api/recording/stop")
def stop_recording() -> dict[str, Any]:
    return engine.stop_recording()


@app.get("/api/recordings")
def list_recordings() -> list[dict[str, Any]]:
    return engine.list_recordings()


@app.get("/api/recordings/compress/status")
def compression_status() -> dict[str, Any]:
    return engine.get_compression_status()


@app.post("/api/recordings/compress/cancel")
def cancel_compression() -> dict[str, Any]:
    return engine.cancel_compression()


@app.post("/api/recordings/{filename}/compress")
def compress_recording(filename: str, payload: dict[str, Any] | None = None) -> dict[str, Any]:
    body = payload or {}
    try:
        return engine.start_compression(
            filename=filename,
            crf=int(body.get("crf", 20)),
            preset=str(body.get("preset", "veryfast")),
            container=str(body.get("container", "mkv")),
        )
    except FileNotFoundError as exc:
        raise HTTPException(status_code=404, detail=str(exc)) from exc
    except Exception as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


def _resolve_recording(filename: str) -> Path:
    rec_dir = Path(engine.config.get("recording", {}).get("directory") or RECORDINGS_DIR).resolve()
    target = (rec_dir / Path(filename).name).resolve()
    if target.parent != rec_dir or not target.exists():
        raise HTTPException(status_code=404, detail="Recording not found")
    return target


@app.get("/api/recordings/{filename}/probe")
def probe_recording(filename: str) -> dict[str, Any]:
    target = _resolve_recording(filename)
    return probe_media_file(target)


@app.get("/api/recordings/{filename}/download")
def download_recording(filename: str) -> FileResponse:
    target = _resolve_recording(filename)
    mt = "video/mp4" if target.suffix.lower() == ".mp4" else "video/x-matroska"
    return FileResponse(path=str(target), filename=target.name, media_type=mt)


@app.get("/api/recordings/{filename}/play")
async def play_recording(filename: str, t: float = Query(default=0.0, ge=0.0)) -> Any:
    """
    YouTube-style instant-seek streaming for any recording (.mkv MJPEG/H.264 + PCM/AAC or .mp4).
    - Already browser-native H.264+AAC .mp4 with t==0: serves directly with HTTP 206 Range seeking.
    - Otherwise uses fast pre-input `-ss <t>` seeking, transcodes PCM->AAC (fixing browser MP4
      playback hangs), remuxes H.264 with zero CPU or encodes MJPEG via VAAPI (with x264 fallback).
    """
    target = _resolve_recording(filename)
    probe = probe_media_file(target)
    vcodec = str((probe.get("video") or {}).get("codec", "")).lower()
    acodec = str((probe.get("audio") or {}).get("codec", "")).lower()
    has_audio = bool(probe.get("audio"))

    # Native MP4 H.264 + AAC (or video-only) supports instant HTTP 206 byte-range seeking directly!
    if target.suffix.lower() == ".mp4" and vcodec == "h264" and (not has_audio or acodec == "aac") and t <= 0.0:
        return FileResponse(path=str(target), media_type="video/mp4")

    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error"]
    env = os.environ.copy()
    use_vaapi = vcodec != "h264" and Path("/dev/dri/renderD128").exists()

    if t > 0:
        cmd.extend(["-ss", f"{t:.2f}"])

    if vcodec == "h264":
        cmd.extend([
            "-i", str(target),
            "-map", "0:v:0",
            "-map", "0:a:0?",
            "-avoid_negative_ts", "make_zero",
            "-c:v", "copy",
        ])
    elif use_vaapi:
        env.setdefault("LIBVA_DRIVER_NAME", "i965")
        cmd.extend([
            "-vaapi_device", "/dev/dri/renderD128",
            "-i", str(target),
            "-map", "0:v:0",
            "-map", "0:a:0?",
            "-avoid_negative_ts", "make_zero",
            "-vf", "format=nv12,hwupload",
            "-c:v", "h264_vaapi",
            "-rc_mode", "CQP",
            "-qp", "22",
            "-g", "60",
            "-bf", "0",
        ])
    else:
        cmd.extend([
            "-i", str(target),
            "-map", "0:v:0",
            "-map", "0:a:0?",
            "-avoid_negative_ts", "make_zero",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-tune", "zerolatency",
            "-crf", "24",
            "-pix_fmt", "yuv420p",
            "-g", "60",
        ])

    # MP4 container requires AAC audio (never raw pcm_s16le which causes infinite loading!)
    if has_audio:
        if acodec == "aac":
            cmd.extend(["-c:a", "copy"])
        else:
            cmd.extend(["-c:a", "aac", "-b:a", "160k", "-ac", "2", "-ar", "48000"])
    else:
        cmd.append("-an")

    cmd.extend(["-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "pipe:1"])
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env)

    async def stream_chunks():
        loop = asyncio.get_running_loop()
        try:
            assert proc.stdout is not None
            while True:
                chunk = await loop.run_in_executor(None, proc.stdout.read, 65536)
                if not chunk:
                    break
                yield chunk
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2.0)
                except subprocess.TimeoutExpired:
                    proc.kill()

    return StreamingResponse(
        stream_chunks(),
        media_type="video/mp4",
        headers={"Cache-Control": "no-store"},
    )


@app.get("/api/recordings/{filename}/play-av")
async def play_recording_av(filename: str, t: float = Query(default=0.0, ge=0.0)) -> StreamingResponse:
    """
    Lightweight native binary A/V stream for StreamStudio.exe built-in player.
    Transcodes/scales to fast MJPEG + PCM S16LE 48kHz stereo Matroska clusters and
    streams framed packets: [type: u8 (1=JPEG, 2=PCM), pts_ms: u32 LE, len: u32 LE, payload].
    """
    target = _resolve_recording(filename)
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error"]
    if t > 0:
        cmd.extend(["-ss", f"{t:.2f}"])
    cmd.extend([
        "-i", str(target),
        "-map", "0:v:0",
        "-map", "0:a:0?",
        "-vf", "scale='min(1920,iw)':-2",
        "-r", "30",
        "-c:v", "mjpeg",
        "-q:v", "2",
        "-ar", "48000",
        "-ac", "2",
        "-c:a", "pcm_s16le",
        "-af", "asetnsamples=n=1024:p=0",
        "-f", "matroska",
        "-cluster_time_limit", "33",
        "-live", "1",
        "pipe:1",
    ])
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    pkt_queue: queue.Queue[bytes | None] = queue.Queue(maxsize=64)
    stop_ev = threading.Event()
    hdr_struct = struct.Struct("<BII")
    start_ms = int(t * 1000)

    def reader_worker() -> None:
        assert proc.stdout is not None
        in_segment = False
        cluster_ts = 0
        try:
            while not stop_ev.is_set():
                eid, _ = read_ebml_vint(proc.stdout, mask_first=False)
                if eid is None:
                    break
                size, _ = read_ebml_vint(proc.stdout, mask_first=True)
                if size is None:
                    break
                if eid == SEGMENT_ID and not in_segment:
                    in_segment = True
                    continue
                payload = read_exact(proc.stdout, size)
                if len(payload) != size:
                    break
                if eid != CLUSTER_ID:
                    continue

                out_batch = bytearray()
                cpos = 0
                plen = len(payload)
                while cpos < plen:
                    ceid, cpos2 = parse_vint_from_buf(payload, cpos, mask_first=False)
                    if cpos2 >= plen:
                        break
                    csize, cpos3 = parse_vint_from_buf(payload, cpos2, mask_first=True)
                    cend = cpos3 + csize
                    if cend > plen:
                        break
                    if ceid == TIMESTAMP_ID and csize > 0:
                        cluster_ts = int.from_bytes(payload[cpos3:cend], "big")
                    elif ceid == SIMPLE_BLOCK_ID and csize >= 4:
                        track_num, bpos = parse_vint_from_buf(payload, cpos3, mask_first=True)
                        if bpos + 3 <= cend:
                            rel_ts = struct.unpack(">h", payload[bpos : bpos + 2])[0]
                            pts_ms = max(0, start_ms + cluster_ts + rel_ts)
                            block_data = payload[bpos + 3 : cend]
                            if track_num == 1 and len(block_data) > 4 and block_data[0] == 0xFF and block_data[1] == 0xD8:
                                out_batch.extend(hdr_struct.pack(1, pts_ms, len(block_data)))
                                out_batch.extend(block_data)
                            elif track_num == 2 and block_data:
                                out_batch.extend(hdr_struct.pack(2, pts_ms, len(block_data)))
                                out_batch.extend(block_data)
                    cpos = cend

                if out_batch:
                    chunk_bytes = bytes(out_batch)
                    while not stop_ev.is_set():
                        try:
                            pkt_queue.put(chunk_bytes, timeout=0.2)
                            break
                        except queue.Full:
                            continue
        except Exception as exc:
            logger.debug("play-av reader ended: %s", exc)
        finally:
            try:
                pkt_queue.put(None, timeout=0.5)
            except queue.Full:
                pass

    threading.Thread(target=reader_worker, daemon=True, name="play-av-reader").start()

    async def stream_av():
        loop = asyncio.get_running_loop()
        try:
            while True:
                item = await loop.run_in_executor(None, pkt_queue.get)
                if item is None:
                    break
                yield item
        finally:
            stop_ev.set()
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=1.5)
                except subprocess.TimeoutExpired:
                    proc.kill()

    return StreamingResponse(
        stream_av(),
        media_type="application/octet-stream",
        headers={"Cache-Control": "no-store"},
    )


@app.delete("/api/recordings/{filename}")
def delete_recording(filename: str) -> dict[str, Any]:
    target = _resolve_recording(filename)
    st = engine.get_status()["recording"]
    if st["active"] and st["filename"] == target.name:
        raise HTTPException(status_code=409, detail="Cannot delete an active recording")
    target.unlink()
    return {"deleted": target.name}


@app.post("/api/stream/{target}/start")
def start_stream(target: str, scene_id: str | None = Query(default=None)) -> dict[str, Any]:
    try:
        return engine.start_stream(target=target, scene_id=scene_id)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    except Exception as exc:
        raise HTTPException(status_code=500, detail=str(exc)) from exc


@app.post("/api/stream/{target}/stop")
def stop_stream(target: str) -> dict[str, Any]:
    try:
        return engine.stop_stream(target=target)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


IMAGE_EXTS = {".png", ".jpg", ".jpeg", ".webp", ".gif"}
VIDEO_EXTS = {".mp4", ".mkv", ".webm", ".mov"}


@app.get("/api/assets")
def list_assets() -> list[dict[str, Any]]:
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    items = []
    for p in sorted(ASSETS_DIR.iterdir()):
        if not p.is_file():
            continue
        ext = p.suffix.lower()
        if ext in IMAGE_EXTS:
            kind = "image"
        elif ext in VIDEO_EXTS:
            kind = "video"
        else:
            continue
        items.append(
            {
                "filename": p.name,
                "url": f"/media/{p.name}",
                "size_bytes": p.stat().st_size,
                "kind": kind,
            }
        )
    return items


@app.post("/api/assets/upload")
async def upload_asset(file: UploadFile = File(...)) -> dict[str, Any]:
    if not file.filename:
        raise HTTPException(status_code=400, detail="Missing filename")
    safe_name = Path(file.filename).name.replace(" ", "_")
    ext = Path(safe_name).suffix.lower()
    if ext not in IMAGE_EXTS and ext not in VIDEO_EXTS:
        raise HTTPException(
            status_code=400,
            detail="Supported formats: PNG, JPG, WebP, GIF, MP4, MKV, WebM, MOV",
        )
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    dest = ASSETS_DIR / safe_name
    with dest.open("wb") as out:
        shutil.copyfileobj(file.file, out)
    kind = "video" if ext in VIDEO_EXTS else "image"
    return {
        "filename": safe_name,
        "url": f"/media/{safe_name}",
        "size_bytes": dest.stat().st_size,
        "kind": kind,
    }


@app.post("/api/browser-overlay/{source_id}/render")
def render_browser_overlay(source_id: str, payload: dict[str, Any]) -> dict[str, Any]:
    """
    Renders a real live URL or HTML browser overlay source transparently via Playwright headless
    Chromium (with Pillow badge fallback when neither URL nor HTML is provided).
    """
    live = bool(payload.get("live", False))
    fps = float(payload.get("refresh_fps", 1.0) or 1.0)
    has_web_target = bool(str(payload.get("url", "") or "").strip() or str(payload.get("html_content", "") or "").strip())

    engine.browser_renderer.stop_live_loop(source_id)
    out_path = engine.browser_renderer.render_once(source_id, payload)
    if live and has_web_target:
        engine.browser_renderer.start_live_loop(source_id, payload, fps=fps)
    engine.overlay_landscape.mark_dirty()
    engine.overlay_portrait.mark_dirty()

    return {
        "rendered": out_path.name,
        "url": f"/media/{out_path.name}",
        "live": live and has_web_target,
    }


@app.post("/api/browser-overlay/{source_id}/stop")
def stop_browser_overlay(source_id: str) -> dict[str, Any]:
    engine.browser_renderer.stop_live_loop(source_id)
    return {"stopped": source_id}


# ------------------------------------------------------------------
# Live Stream Tools (BRB, Privacy Shield, Countdown, Banner, Markers)
# ------------------------------------------------------------------
@app.get("/api/stream-tools")
def get_stream_tools() -> dict[str, Any]:
    return engine.get_stream_tools_state()


@app.put("/api/stream-tools")
def put_stream_tools(payload: dict[str, Any]) -> dict[str, Any]:
    return engine.update_stream_tools(payload)


@app.post("/api/stream-tools/marker")
def post_stream_marker(payload: dict[str, Any] | None = None) -> dict[str, Any]:
    label = str((payload or {}).get("label", ""))
    return engine.add_stream_marker(label)


@app.delete("/api/stream-tools/markers")
def delete_stream_markers() -> dict[str, Any]:
    return engine.clear_stream_markers()


# ------------------------------------------------------------------
# Live Stream Chat (YouTube Live + Twitch IRC + Test Messages)
# ------------------------------------------------------------------
@app.get("/api/chat")
def get_chat_state(limit: int = Query(default=40, ge=1, le=120)) -> dict[str, Any]:
    return engine.chat.get_state(msg_limit=limit)


@app.post("/api/chat/connect")
def connect_chat(payload: dict[str, Any]) -> dict[str, Any]:
    platform = str(payload.get("platform", "youtube"))
    target = str(payload.get("target", ""))
    try:
        return engine.chat.connect(platform, target)
    except Exception as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@app.post("/api/chat/disconnect")
def disconnect_chat() -> dict[str, Any]:
    return engine.chat.disconnect()


@app.post("/api/chat/clear")
def clear_chat() -> dict[str, Any]:
    return engine.chat.clear_messages()


@app.post("/api/chat/test")
def test_chat_message(payload: dict[str, Any] | None = None) -> dict[str, Any]:
    body = payload or {}
    item = engine.chat.push_message(
        author=str(body.get("author", "TestViewer")),
        message=str(body.get("message", "Stream looks super smooth! GG!")),
        badge=str(body.get("badge", "MOD")),
        color=str(body.get("color", "#38bdf8")),
        superchat=str(body.get("superchat", "")),
    )
    return {"ok": True, "message": item, "chat": engine.chat.get_state(msg_limit=40)}


@app.get("/api/preview/frame.jpg")
def preview_frame() -> Response:
    _, jpeg = engine.get_latest_preview_jpeg(last_seq=0, timeout=0.5)
    if not jpeg:
        return Response(status_code=204)
    return Response(content=jpeg, media_type="image/jpeg", headers={"Cache-Control": "no-store"})


@app.get("/api/preview/mjpeg")
async def preview_mjpeg(fps: int = Query(default=20, ge=1, le=120)) -> StreamingResponse:
    interval = 1.0 / float(fps)

    async def frame_generator():
        last_seq = 0
        loop = asyncio.get_running_loop()
        next_t = loop.time()
        while True:
            seq, jpeg = await loop.run_in_executor(None, engine.get_latest_preview_jpeg, last_seq, 0.5)
            if jpeg and seq != last_seq:
                last_seq = seq
                header = (
                    b"--frame\r\n"
                    b"Content-Type: image/jpeg\r\n"
                    + f"Content-Length: {len(jpeg)}\r\n\r\n".encode("ascii")
                )
                yield header + jpeg + b"\r\n"
            else:
                await asyncio.sleep(0.25)
                continue
            now = loop.time()
            next_t = max(now, next_t + interval)
            delay = next_t - now
            if delay > 0.001:
                await asyncio.sleep(delay)

    return StreamingResponse(
        frame_generator(),
        media_type="multipart/x-mixed-replace; boundary=frame",
        headers={"Cache-Control": "no-store"},
    )


@app.websocket("/ws/telemetry")
async def ws_telemetry(websocket: WebSocket) -> None:
    await websocket.accept()

    async def sender() -> None:
        last_cfg_ver = engine.config_version
        while True:
            await websocket.send_json({"type": "status", "data": engine.get_status()})
            cur_ver = engine.config_version
            if cur_ver != last_cfg_ver:
                last_cfg_ver = cur_ver
                await websocket.send_json({"type": "config", "data": engine.get_public_config()})
            await asyncio.sleep(0.1)

    send_task = asyncio.create_task(sender())
    try:
        while True:
            msg = await websocket.receive_json()
            action = msg.get("action")
            if action == "switch_scene":
                orientation = msg.get("orientation", "landscape")
                scene_id = msg.get("scene_id")
                key = "active_portrait_scene_id" if orientation == "portrait" else "active_landscape_scene_id"
                engine.update_config({key: scene_id})
                await websocket.send_json({"type": "config", "data": engine.get_public_config()})
            elif action == "set_audio":
                engine.update_config({"audio": msg.get("audio", {})})
                await websocket.send_json({"type": "config", "data": engine.get_public_config()})
    except WebSocketDisconnect:
        pass
    except Exception as exc:
        logger.debug("WebSocket closed: %s", exc)
    finally:
        send_task.cancel()


@app.websocket("/ws/audio-in/{channel}")
async def ws_audio_in(websocket: WebSocket, channel: str) -> None:
    if channel not in ("mic", "desktop"):
        await websocket.close(code=1008)
        return
    await websocket.accept()
    bridge = engine.mic_bridge if channel == "mic" else engine.desktop_bridge
    try:
        while True:
            data = await websocket.receive_bytes()
            bridge.push_pcm(data)
    except WebSocketDisconnect:
        pass
    except Exception as exc:
        logger.debug("Audio-in %s closed: %s", channel, exc)
    finally:
        bridge.set_connected(False)


@app.websocket("/ws/discord-audio-in")
async def ws_discord_audio_in(websocket: WebSocket) -> None:
    """Receives 48 kHz stereo S16LE Windows Mic PCM and routes it to Discord's virtual mic."""
    await websocket.accept()
    try:
        while True:
            data = await websocket.receive_bytes()
            engine.discord_audio.push_mic_pcm(data)
    except WebSocketDisconnect:
        pass
    except Exception as exc:
        logger.debug("Discord audio-in closed: %s", exc)
    finally:
        engine.discord_audio.set_mic_disconnected()


@app.websocket("/ws/discord-audio-out")
async def ws_discord_audio_out(websocket: WebSocket) -> None:
    """Streams 48 kHz stereo S16LE Discord voice from Ubuntu to Windows headphones."""
    await websocket.accept()
    loop = asyncio.get_running_loop()
    q: asyncio.Queue[bytes] = asyncio.Queue(maxsize=8)
    engine.discord_audio.subscribe_out(loop, q)
    try:
        while True:
            pkt = await q.get()
            await websocket.send_bytes(pkt)
    except WebSocketDisconnect:
        pass
    except Exception as exc:
        logger.debug("Discord audio-out closed: %s", exc)
    finally:
        engine.discord_audio.unsubscribe_out(q)


_server_update_lock = threading.Lock()
_server_update_state: dict[str, Any] = {
    "current_version": SERVER_VERSION,
    "latest_version": "",
    "update_available": False,
    "up_to_date": False,
    "checking": False,
    "updating": False,
    "restarting": False,
    "status_msg": "",
    "release_notes": "",
    "error": None,
    "logs": [],
}


def _parse_semver(ver: str) -> tuple[int, int, int]:
    clean = (ver or "").strip().lstrip("vV")
    nums: list[int] = []
    for part in clean.split(".")[:3]:
        digits = "".join(ch for ch in part if ch.isdigit())
        nums.append(int(digits) if digits else 0)
    while len(nums) < 3:
        nums.append(0)
    return (nums[0], nums[1], nums[2])


def _server_update_log(msg: str) -> None:
    with _server_update_lock:
        _server_update_state["status_msg"] = msg
        logs = _server_update_state["logs"]
        logs.append(msg)
        if len(logs) > 120:
            del logs[:-120]


def _run_server_update_check() -> None:
    try:
        req = urllib.request.Request(
            GITHUB_RELEASES_API,
            headers={
                "Accept": "application/vnd.github+json",
                "User-Agent": f"FrameLink-Server/{SERVER_VERSION}",
            },
        )
        with urllib.request.urlopen(req, timeout=12) as resp:
            data = _json.loads(resp.read().decode("utf-8"))
        tag = str(data.get("tag_name") or "").strip()
        latest = tag.lstrip("vV")
        notes = str(data.get("body") or "")
        newer = bool(latest) and _parse_semver(latest) > _parse_semver(SERVER_VERSION)
        with _server_update_lock:
            _server_update_state["checking"] = False
            _server_update_state["latest_version"] = latest
            _server_update_state["release_notes"] = notes
            _server_update_state["update_available"] = newer
            _server_update_state["up_to_date"] = not newer
            _server_update_state["error"] = None
            _server_update_state["status_msg"] = (
                f"Ubuntu Server update v{latest} available!" if newer else f"Ubuntu Server v{SERVER_VERSION} is up to date"
            )
    except Exception as exc:
        with _server_update_lock:
            _server_update_state["checking"] = False
            _server_update_state["error"] = f"Check failed: {exc}"


def _run_server_update_apply() -> None:
    try:
        if not (BASE_DIR / ".git").exists():
            raise RuntimeError(f"Git repository not found at {BASE_DIR}; re-run Ubuntu Setup Wizard to enable 1-click updates.")

        _server_update_log("[1/3] Fetching latest FrameLink release from GitHub...")
        for args in (
            ["git", "-C", str(BASE_DIR), "fetch", "--depth=1", "origin", "main"],
            ["git", "-C", str(BASE_DIR), "reset", "--hard", "origin/main"],
        ):
            proc = subprocess.run(args, capture_output=True, text=True, timeout=120)
            out = (proc.stdout + "\n" + proc.stderr).strip()
            for line in out.splitlines():
                if line.strip():
                    _server_update_log(f"  {line.strip()}")
            if proc.returncode != 0:
                raise RuntimeError(f"Command failed ({' '.join(args)}): {out}")

        req_file = BASE_DIR / "requirements.txt"
        if req_file.exists():
            _server_update_log("[2/3] Syncing Python server dependencies...")
            proc = subprocess.run(
                [sys.executable, "-m", "pip", "install", "-q", "-r", str(req_file)],
                capture_output=True,
                text=True,
                timeout=180,
            )
            if proc.returncode != 0:
                _server_update_log(f"  pip warning: {(proc.stderr or proc.stdout).strip()[:200]}")

        _server_update_log("[3/3] Update installed! Restarting Ubuntu FrameLink Server...")
        with _server_update_lock:
            _server_update_state["updating"] = False
            _server_update_state["restarting"] = True
            _server_update_state["update_available"] = False
            _server_update_state["up_to_date"] = True
            _server_update_state["error"] = None

        time.sleep(1.5)
        logger.info("Triggering graceful SIGTERM for systemd auto-restart after self-update")
        os.kill(os.getpid(), signal.SIGTERM)
    except Exception as exc:
        logger.exception("Ubuntu server self-update failed")
        with _server_update_lock:
            _server_update_state["updating"] = False
            _server_update_state["restarting"] = False
            _server_update_state["error"] = str(exc)


@app.get("/api/system/update/status")
def system_update_status() -> dict[str, Any]:
    with _server_update_lock:
        return dict(_server_update_state)


@app.post("/api/system/update/check")
def system_update_check() -> dict[str, Any]:
    with _server_update_lock:
        if not _server_update_state["checking"] and not _server_update_state["updating"]:
            _server_update_state["checking"] = True
            _server_update_state["error"] = None
            _server_update_state["status_msg"] = "Checking GitHub Releases..."
            threading.Thread(target=_run_server_update_check, daemon=True).start()
        return dict(_server_update_state)


@app.post("/api/system/update/apply")
def system_update_apply(force: bool = False) -> dict[str, Any]:
    st = engine.get_status()
    busy_live = (
        st["recording"]["active"]
        or st["streaming"]["landscape"]["active"]
        or st["streaming"]["portrait"]["active"]
    )
    if busy_live and not force:
        raise HTTPException(
            status_code=409,
            detail="Stop active recording/streaming before updating the Ubuntu server (or pass force=true).",
        )
    with _server_update_lock:
        if _server_update_state["updating"] or _server_update_state["restarting"]:
            return dict(_server_update_state)
        _server_update_state["updating"] = True
        _server_update_state["restarting"] = False
        _server_update_state["error"] = None
        _server_update_state["logs"] = []
        _server_update_state["status_msg"] = "Starting Ubuntu server update..."
        threading.Thread(target=_run_server_update_apply, daemon=True).start()
        return dict(_server_update_state)


# Mount uploaded media overlays at /media so /assets remains reserved for Vite's frontend bundle
app.mount("/media", StaticFiles(directory=str(ASSETS_DIR)), name="media")

FRONTEND_DIST = BASE_DIR / "frontend" / "dist"
if FRONTEND_DIST.exists():
    app.mount("/", StaticFiles(directory=str(FRONTEND_DIST), html=True), name="frontend")
else:
    @app.get("/")
    def index_placeholder() -> HTMLResponse:
        return HTMLResponse(
            "<html><body style='background:#090b10;color:#e2e8f0;font-family:sans-serif;padding:2rem'>"
            "<h2>FrameLink Server Running</h2>"
            "<p>Frontend build not found yet at <code>frontend/dist</code>.</p>"
            "</body></html>"
        )
