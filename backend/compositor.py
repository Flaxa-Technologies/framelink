from __future__ import annotations

from pathlib import Path
from typing import Any

from .config import ASSETS_DIR

FONT_REGULAR = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
FONT_MONO = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"
FONT_SERIF = "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf"

FONT_MAP = {
    "sans-bold": FONT_BOLD,
    "sans": FONT_REGULAR,
    "mono": FONT_MONO,
    "serif": FONT_SERIF,
}


def _escape_drawtext(text: str) -> str:
    return (
        text.replace("\\", "\\\\")
        .replace(":", "\\:")
        .replace("'", "\\'")
        .replace("%", "\\%")
        .replace("\n", "\\n")
    )


def _ffmpeg_color(hex_color: str, default: str = "0x090b0f") -> str:
    if not hex_color:
        return default
    c = hex_color.strip()
    if c.startswith("#"):
        hex_part = c[1:]
        if len(hex_part) == 8:
            rgb = hex_part[:6]
            alpha = int(hex_part[6:8], 16) / 255.0
            return f"0x{rgb}@{alpha:.2f}"
        if len(hex_part) == 6:
            return f"0x{hex_part}"
    return c


def is_pure_passthrough_scene(scene: dict[str, Any], primary_video_device: str) -> bool:
    """True when scene is solely full-frame primary HDMI capture with zero overlays/crops."""
    cw = int(scene.get("canvas_width", 1920))
    ch = int(scene.get("canvas_height", 1080))
    if cw != 1920 or ch != 1080:
        return False
    enabled = [s for s in scene.get("sources", []) if s.get("enabled", True)]
    if len(enabled) != 1:
        return False
    s = enabled[0]
    if s.get("type") != "hdmi":
        return False
    if s.get("device", primary_video_device) != primary_video_device:
        return False
    if (
        int(s.get("x", 0)) != 0
        or int(s.get("y", 0)) != 0
        or int(s.get("width", 1920)) != 1920
        or int(s.get("height", 1080)) != 1080
    ):
        return False
    if s.get("crop_w") and int(s["crop_w"]) != 1920:
        return False
    if s.get("crop_h") and int(s["crop_h"]) != 1080:
        return False
    return True


def scene_uses_cpu_overlay(scene: dict[str, Any]) -> bool:
    """True when scene requires CPU alpha overlay blending (image/video/browser/webcam/multi-hdmi)."""
    enabled = [s for s in scene.get("sources", []) if s.get("enabled", True)]
    hdmi_count = sum(1 for s in enabled if s.get("type") == "hdmi")
    if hdmi_count > 1:
        return True
    return any(s.get("type") in ("image", "video", "browser", "webcam", "background") for s in enabled)


def build_scene_ffmpeg_inputs_and_filter(
    scene: dict[str, Any],
    primary_video_device: str = "/dev/video0",
    target_fps: int = 60,
    emit_preview_stream: bool = False,
) -> tuple[list[str], str, str, str | None, bool]:
    """
    Build extra FFmpeg input args and filter_complex graph for a scene.
    Input 0 is the Matroska ingest hub stream (1920x1080@60fps MJPEG + PCM audio).

    Uses VAAPI GPU-only path whenever possible; when CPU overlays (drawtext/images/crops)
    are needed, avoids unnecessary synthetic canvas blending by placing the primary HDMI
    source directly as the base layer to preserve exact A/V PTS and maximize FPS on Haswell.
    """
    cw = int(scene.get("canvas_width", 1920))
    ch = int(scene.get("canvas_height", 1080))
    bg_color = _ffmpeg_color(scene.get("background_color", "#090b0f"), "0x090b0f")

    sources = sorted(
        [s for s in scene.get("sources", []) if s.get("enabled", True)],
        key=lambda item: int(item.get("z_index", 0)),
    )

    extra_inputs: list[str] = []
    next_input_idx = 1
    filter_parts: list[str] = []

    fps_filter = f"fps={target_fps}," if target_fps < 60 else ""

    # Fast 100% GPU path: single HDMI source with no crop (uses scale_vaapi + pad_vaapi)
    only_hdmi = len(sources) == 1 and sources[0].get("type") == "hdmi"
    if only_hdmi and not emit_preview_stream:
        s = sources[0]
        crop_x = int(s.get("crop_x", 0))
        crop_y = int(s.get("crop_y", 0))
        crop_w = int(s.get("crop_w", 1920))
        crop_h = int(s.get("crop_h", 1080))
        dx = int(s.get("x", 0))
        dy = int(s.get("y", 0))
        dw = max(2, int(s.get("width", cw)) & ~1)
        dh = max(2, int(s.get("height", ch)) & ~1)

        if crop_x == 0 and crop_y == 0 and crop_w == 1920 and crop_h == 1080:
            if dx == 0 and dy == 0 and dw == cw and dh == ch:
                filter_complex = f"[0:v]{fps_filter}scale_vaapi=w={cw}:h={ch}:format=nv12[vout]"
            else:
                filter_complex = (
                    f"[0:v]{fps_filter}scale_vaapi=w={dw}:h={dh}:format=nv12,"
                    f"pad_vaapi=w={cw}:h={ch}:x={dx}:y={dy}:color={bg_color}[vout]"
                )
            return extra_inputs, filter_complex, "[vout]", None, False

    hdmi_sources = [s for s in sources if s.get("type") == "hdmi"]
    non_hdmi_sources = [s for s in sources if s.get("type") != "hdmi"]

    # Optimize common case: single HDMI source acts directly as base canvas (zero full-frame overlay!)
    uses_synthetic_base = len(hdmi_sources) != 1
    cur_canvas = ""
    step = 0
    remaining_sources = sources

    if not uses_synthetic_base:
        base_hdmi = hdmi_sources[0]
        crop_x = int(base_hdmi.get("crop_x", 0))
        crop_y = int(base_hdmi.get("crop_y", 0))
        crop_w = max(2, min(1920 - crop_x, int(base_hdmi.get("crop_w", 1920))))
        crop_h = max(2, min(1080 - crop_y, int(base_hdmi.get("crop_h", 1080))))
        dx = int(base_hdmi.get("x", 0))
        dy = int(base_hdmi.get("y", 0))
        dw = max(2, int(base_hdmi.get("width", cw)) & ~1)
        dh = max(2, int(base_hdmi.get("height", ch)) & ~1)

        has_crop = crop_x != 0 or crop_y != 0 or crop_w != 1920 or crop_h != 1080
        needs_pad = dx != 0 or dy != 0 or dw != cw or dh != ch

        if not has_crop:
            if needs_pad:
                filter_parts.append(
                    f"[0:v]{fps_filter}scale_vaapi=w={dw}:h={dh}:format=nv12,"
                    f"pad_vaapi=w={cw}:h={ch}:x={dx}:y={dy}:color={bg_color},"
                    f"hwdownload,format=nv12[canvas0]"
                )
            else:
                filter_parts.append(f"[0:v]{fps_filter}scale_vaapi=format=nv12,hwdownload,format=nv12[canvas0]")
        else:
            chain = [
                f"[0:v]{fps_filter}scale_vaapi=format=nv12,hwdownload,format=nv12",
                f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}",
            ]
            if dw != crop_w or dh != crop_h:
                chain.append(f"scale={dw}:{dh}:flags=fast_bilinear")
            if needs_pad:
                chain.append(f"pad={cw}:{ch}:{dx}:{dy}:color={bg_color}")
            filter_parts.append(",".join(chain) + "[canvas0]")

        cur_canvas = "[canvas0]"
        remaining_sources = non_hdmi_sources
    else:
        filter_parts.append(f"color=c={bg_color}:s={cw}x{ch}:r={target_fps},format=nv12[canvas0]")
        cur_canvas = "[canvas0]"
        if hdmi_sources:
            labels = "".join(f"[hdmi_src{i}]" for i in range(len(hdmi_sources)))
            filter_parts.append(
                f"[0:v]{fps_filter}scale_vaapi=format=nv12,hwdownload,format=nv12,setpts=PTS-STARTPTS,split={len(hdmi_sources)}{labels}"
            )

    hdmi_idx = 0
    for src in remaining_sources:
        stype = src.get("type", "")
        dx = int(src.get("x", 0))
        dy = int(src.get("y", 0))
        dw = max(2, int(src.get("width", cw)) & ~1)
        dh = max(2, int(src.get("height", ch)) & ~1)

        if stype == "hdmi":
            in_lbl = f"[hdmi_src{hdmi_idx}]"
            hdmi_idx += 1
            crop_w = max(2, min(1920, int(src.get("crop_w", 1920))))
            crop_h = max(2, min(1080, int(src.get("crop_h", 1080))))
            crop_x = int(src.get("crop_x", 0))
            crop_y = int(src.get("crop_y", 0))
            chain = []
            if crop_w < 1920 or crop_h < 1080 or crop_x > 0 or crop_y > 0:
                chain.append(f"crop={crop_w}:{crop_h}:{crop_x}:{crop_y}")
            if dw != crop_w or dh != crop_h:
                chain.append(f"scale={dw}:{dh}:flags=fast_bilinear")
            chain.append("format=nv12")
            fg_lbl = f"[fg_{step}]"
            filter_parts.append(f"{in_lbl}{','.join(chain)}{fg_lbl}")
            next_canvas = f"[canvas_{step + 1}]"
            eof_opt = "eof_action=endall:shortest=1" if hdmi_idx == 1 else "eof_action=pass:shortest=0"
            filter_parts.append(f"{cur_canvas}{fg_lbl}overlay=x={dx}:y={dy}:{eof_opt}{next_canvas}")
            cur_canvas = next_canvas
            step += 1

        elif stype == "webcam":
            dev = src.get("device", "/dev/video2")
            if dev and dev != primary_video_device and Path(dev).exists():
                extra_inputs.extend(
                    [
                        "-f",
                        "v4l2",
                        "-input_format",
                        "mjpeg",
                        "-video_size",
                        "1280x720",
                        "-framerate",
                        "30",
                        "-thread_queue_size",
                        "256",
                        "-i",
                        dev,
                    ]
                )
                in_idx = next_input_idx
                next_input_idx += 1
                fg_lbl = f"[fg_{step}]"
                filter_parts.append(
                    f"[{in_idx}:v]scale={dw}:{dh}:flags=fast_bilinear,format=nv12{fg_lbl}"
                )
                next_canvas = f"[canvas_{step + 1}]"
                filter_parts.append(
                    f"{cur_canvas}{fg_lbl}overlay=x={dx}:y={dy}:eof_action=pass:shortest=0{next_canvas}"
                )
                cur_canvas = next_canvas
                step += 1

        elif stype in ("image", "background"):
            rel_path = src.get("asset_path", "")
            img_path = Path(rel_path)
            if not img_path.is_absolute():
                img_path = ASSETS_DIR / rel_path
            if rel_path and img_path.exists():
                extra_inputs.extend(["-i", str(img_path)])
                in_idx = next_input_idx
                next_input_idx += 1
                fg_lbl = f"[fg_{step}]"
                filter_parts.append(
                    f"[{in_idx}:v]scale={dw}:{dh}:flags=bilinear,format=rgba{fg_lbl}"
                )
                next_canvas = f"[canvas_{step + 1}]"
                filter_parts.append(
                    f"{cur_canvas}{fg_lbl}overlay=x={dx}:y={dy}:eof_action=repeat:format=auto{next_canvas}"
                )
                cur_canvas = next_canvas
                step += 1

        elif stype == "video":
            rel_path = src.get("asset_path", "")
            vid_path = Path(rel_path)
            if not vid_path.is_absolute():
                vid_path = ASSETS_DIR / rel_path
            if rel_path and vid_path.exists():
                loop_flag = "-1" if src.get("loop", True) else "0"
                extra_inputs.extend(["-stream_loop", loop_flag, "-i", str(vid_path)])
                in_idx = next_input_idx
                next_input_idx += 1
                fg_lbl = f"[fg_{step}]"
                opacity = float(src.get("opacity", 1.0))
                if opacity < 0.99:
                    filter_parts.append(
                        f"[{in_idx}:v]fps={target_fps},scale={dw}:{dh}:flags=fast_bilinear,"
                        f"format=rgba,colorchannelmixer=aa={opacity:.2f}{fg_lbl}"
                    )
                else:
                    filter_parts.append(
                        f"[{in_idx}:v]fps={target_fps},scale={dw}:{dh}:flags=fast_bilinear,format=rgba{fg_lbl}"
                    )
                next_canvas = f"[canvas_{step + 1}]"
                filter_parts.append(
                    f"{cur_canvas}{fg_lbl}overlay=x={dx}:y={dy}:eof_action=pass:format=auto:shortest=0{next_canvas}"
                )
                cur_canvas = next_canvas
                step += 1

        elif stype == "browser":
            snap_path = ASSETS_DIR / f"browser_{src.get('id', 'overlay')}.png"
            if snap_path.exists():
                has_live = bool(src.get("url") or src.get("html_content"))
                if has_live:
                    # Reload PNG every 1s so live Chromium browser widgets update continuously
                    extra_inputs.extend(["-loop", "1", "-framerate", "1", "-i", str(snap_path)])
                else:
                    extra_inputs.extend(["-i", str(snap_path)])
                in_idx = next_input_idx
                next_input_idx += 1
                fg_lbl = f"[fg_{step}]"
                filter_parts.append(
                    f"[{in_idx}:v]scale={dw}:{dh}:flags=bilinear,format=rgba{fg_lbl}"
                )
                next_canvas = f"[canvas_{step + 1}]"
                filter_parts.append(
                    f"{cur_canvas}{fg_lbl}overlay=x={dx}:y={dy}:eof_action=repeat:format=auto{next_canvas}"
                )
                cur_canvas = next_canvas
                step += 1

        elif stype == "text":
            text_val = _escape_drawtext(str(src.get("text", "LIVE")))
            font_size = int(src.get("font_size", 32))
            font_file = FONT_MAP.get(str(src.get("font_family", "sans-bold")), FONT_BOLD)
            font_color = _ffmpeg_color(src.get("color", "#ffffff"), "0xffffff")
            box_enabled = src.get("box_enabled", bool(src.get("bg_color", "")))
            bg_c = src.get("bg_color", "")
            box_pad = int(src.get("box_padding", 10))
            box_part = ""
            if box_enabled and bg_c:
                box_part = f":box=1:boxcolor={_ffmpeg_color(bg_c, '0x000000@0.6')}:boxborderw={box_pad}"
            next_canvas = f"[canvas_{step + 1}]"
            filter_parts.append(
                f"{cur_canvas}drawtext=fontfile={font_file}:text='{text_val}':"
                f"x={dx}:y={dy}:fontsize={font_size}:fontcolor={font_color}{box_part}{next_canvas}"
            )
            cur_canvas = next_canvas
            step += 1

    preview_lbl: str | None = None
    if emit_preview_stream:
        filter_parts.append(f"{cur_canvas}split=2[vpre_encode][vpre_prev]")
        filter_parts.append("[vpre_encode]format=nv12,hwupload[vout]")
        pw = 640 if cw > ch else 360
        filter_parts.append(f"[vpre_prev]fps=15,scale={pw}:-2:flags=fast_bilinear[vprev]")
        preview_lbl = "[vprev]"
    else:
        filter_parts.append(f"{cur_canvas}format=nv12,hwupload[vout]")

    return extra_inputs, ";".join(filter_parts), "[vout]", preview_lbl, uses_synthetic_base
