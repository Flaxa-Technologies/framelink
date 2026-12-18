from __future__ import annotations

import logging
import socket
import threading
import time
from pathlib import Path
from typing import Any, Callable

from PIL import Image, ImageDraw, ImageFont

from .compositor import FONT_BOLD, FONT_MAP
from .config import ASSETS_DIR

logger = logging.getLogger("stream_studio.live_overlay")


def _parse_hex_rgba(hex_color: str, default: tuple[int, int, int, int] = (255, 255, 255, 255)) -> tuple[int, int, int, int]:
    if not hex_color:
        return default
    c = hex_color.strip().lstrip("#")
    try:
        if len(c) == 6:
            return (int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16), 255)
        if len(c) == 8:
            return (int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16), int(c[6:8], 16))
    except ValueError:
        pass
    return default


class LiveOverlayBridge:
    """
    Renders the active scene's overlays (images, backgrounds, text, browser widgets)
    PLUS live Stream Tools (Starting Soon countdown, BRB screen, Privacy Shield,
    Lower-Third banner, optional on-stream chat) into an RGBA framebuffer and streams
    it continuously over loopback TCP to running FFmpeg broadcast/recording pipelines.

    Changing, hiding, removing, moving, or switching scenes/overlays updates the live
    stream within ~250ms with ZERO RTMP disconnect or FFmpeg restart.
    """

    def __init__(
        self,
        orientation: str,
        width: int,
        height: int,
        get_state_fn: Callable[[], tuple[dict[str, Any], dict[str, Any], list[dict[str, Any]]]],
        fps: int = 4,
    ) -> None:
        self.orientation = orientation
        self.width = width
        self.height = height
        self.fps = max(1, min(15, int(fps)))
        self._get_state = get_state_fn

        self._lock = threading.Lock()
        self._empty_rgba: bytes = bytes(self.width * self.height * 4)
        self._frame_rgba: bytes = self._empty_rgba
        self._dirty = True
        self._last_render_ts = 0.0
        self._last_asset_sig: tuple[Any, ...] = ()
        self._active_clients = 0

        # Small bounded caches so repeated renders take <5ms and never leak RAM
        self._img_cache: dict[tuple[str, int, int, int, int], Image.Image] = {}
        self._font_cache: dict[tuple[str, int], ImageFont.FreeTypeFont | ImageFont.ImageFont] = {}

        self._srv_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._srv_sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._srv_sock.bind(("127.0.0.1", 0))
        self._srv_sock.listen(4)
        self._srv_sock.settimeout(1.0)
        self.port: int = self._srv_sock.getsockname()[1]

        self._running = True
        self._accept_thread = threading.Thread(
            target=self._accept_loop, daemon=True, name=f"live-overlay-{orientation}"
        )
        self._accept_thread.start()

    def mark_dirty(self) -> None:
        with self._lock:
            self._dirty = True

    def _get_font(self, family: str, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
        size = max(10, min(220, int(size)))
        key = (family, size)
        f = self._font_cache.get(key)
        if f is not None:
            return f
        path = FONT_MAP.get(family, FONT_BOLD)
        try:
            f = ImageFont.truetype(path, size)
        except Exception:
            f = ImageFont.load_default()
        if len(self._font_cache) > 48:
            self._font_cache.clear()
        self._font_cache[key] = f
        return f

    @staticmethod
    def _blit_rgba(canvas: Image.Image, ov: Image.Image, dx: int, dy: int) -> None:
        cw, ch = canvas.size
        ow, oh = ov.size
        src_x0 = max(0, -dx)
        src_y0 = max(0, -dy)
        dst_x0 = max(0, dx)
        dst_y0 = max(0, dy)
        copy_w = min(ow - src_x0, cw - dst_x0)
        copy_h = min(oh - src_y0, ch - dst_y0)
        if copy_w <= 0 or copy_h <= 0:
            return
        if src_x0 == 0 and src_y0 == 0 and copy_w == ow and copy_h == oh:
            canvas.alpha_composite(ov, dest=(dst_x0, dst_y0))
        else:
            canvas.alpha_composite(
                ov.crop((src_x0, src_y0, src_x0 + copy_w, src_y0 + copy_h)),
                dest=(dst_x0, dst_y0),
            )

    def _load_image_cached(self, path: Path, dw: int, dh: int, opacity: float) -> Image.Image | None:
        try:
            st = path.stat()
        except OSError:
            return None
        op_q = int(round(max(0.0, min(1.0, opacity)) * 100))
        key = (str(path), st.st_mtime_ns, dw, dh, op_q)
        cached = self._img_cache.get(key)
        if cached is not None:
            return cached
        try:
            with Image.open(path) as im:
                rgba = im.convert("RGBA")
                if rgba.size != (dw, dh):
                    rgba = rgba.resize((dw, dh), Image.Resampling.BILINEAR)
                if op_q < 100:
                    r, g, b, a = rgba.split()
                    a = a.point(lambda px: (px * op_q) // 100)
                    rgba = Image.merge("RGBA", (r, g, b, a))
            if len(self._img_cache) > 16:
                self._img_cache.clear()
            self._img_cache[key] = rgba
            return rgba
        except Exception as exc:
            logger.warning("Failed to load overlay image %s: %s", path, exc)
            return None

    def _asset_mtime_sig(self, scene: dict[str, Any], tools: dict[str, Any], chat_msgs: list[dict[str, Any]]) -> tuple[Any, ...]:
        sig: list[Any] = []
        for s in scene.get("sources", []):
            if not s.get("enabled", True):
                continue
            st = s.get("type")
            if st == "browser":
                p = ASSETS_DIR / f"browser_{s.get('id', 'overlay')}.png"
                try:
                    sig.append((p.name, p.stat().st_mtime_ns))
                except OSError:
                    sig.append((p.name, 0))
            elif st in ("image", "background"):
                rel = str(s.get("asset_path", ""))
                if rel:
                    p = Path(rel) if Path(rel).is_absolute() else ASSETS_DIR / rel
                    try:
                        sig.append((p.name, p.stat().st_mtime_ns))
                    except OSError:
                        sig.append((p.name, 0))
        if tools.get("countdown_active"):
            rem = max(0, int(round(float(tools.get("countdown_end_epoch", 0.0)) - time.time())))
            sig.append(("cd", rem))
        if tools.get("chat_on_stream"):
            sig.append(("chat", chat_msgs[-1].get("seq", 0) if chat_msgs else 0))
        return tuple(sig)

    def _render_now(self) -> bytes:
        scene, tools, chat_msgs = self._get_state()
        cw, ch = self.width, self.height
        src_cw = max(1, int(scene.get("canvas_width", cw)))
        src_ch = max(1, int(scene.get("canvas_height", ch)))
        sx = cw / float(src_cw)
        sy = ch / float(src_ch)

        sources = sorted(
            [s for s in scene.get("sources", []) if s.get("enabled", True)],
            key=lambda item: int(item.get("z_index", 0)),
        )
        has_hdmi = any(s.get("type") == "hdmi" for s in sources)
        overlay_sources = [s for s in sources if s.get("type") in ("image", "background", "browser", "text")]

        privacy = bool(tools.get("privacy_shield", False))
        brb = bool(tools.get("brb_active", False))
        cd_active = bool(tools.get("countdown_active", False))
        cd_rem = max(0, int(round(float(tools.get("countdown_end_epoch", 0.0)) - time.time()))) if cd_active else 0
        if cd_active and cd_rem <= 0 and bool(tools.get("countdown_auto_hide", True)):
            cd_active = False
        banner = bool(tools.get("banner_active", False)) and bool(str(tools.get("banner_text", "")).strip())
        chat_on = bool(tools.get("chat_on_stream", False)) and bool(chat_msgs)

        # Fast path: live HDMI scene with zero overlays and zero active stream tools -> pre-allocated clear buffer
        if has_hdmi and not overlay_sources and not privacy and not brb and not cd_active and not banner and not chat_on:
            return self._empty_rgba

        # Base canvas: transparent if HDMI is visible, opaque scene background if HDMI is hidden/absent
        if has_hdmi:
            canvas = Image.new("RGBA", (cw, ch), (0, 0, 0, 0))
        else:
            bg_rgba = _parse_hex_rgba(str(scene.get("background_color", "#090b0f")), (9, 11, 15, 255))
            canvas = Image.new("RGBA", (cw, ch), (bg_rgba[0], bg_rgba[1], bg_rgba[2], 255))
        draw = ImageDraw.Draw(canvas)

        # 1. Render scene overlay sources (images, backgrounds, browser snapshots, text)
        for src in overlay_sources:
            stype = src.get("type", "")
            dx = int(round(int(src.get("x", 0)) * sx))
            dy = int(round(int(src.get("y", 0)) * sy))
            dw = max(2, int(round(int(src.get("width", src_cw)) * sx)))
            dh = max(2, int(round(int(src.get("height", src_ch)) * sy)))
            opacity = float(src.get("opacity", 1.0))

            if stype in ("image", "background"):
                rel = str(src.get("asset_path", ""))
                if not rel:
                    continue
                img_path = Path(rel) if Path(rel).is_absolute() else ASSETS_DIR / rel
                ov = self._load_image_cached(img_path, dw, dh, opacity)
                if ov is not None:
                    self._blit_rgba(canvas, ov, dx, dy)

            elif stype == "browser":
                snap_path = ASSETS_DIR / f"browser_{src.get('id', 'overlay')}.png"
                ov = self._load_image_cached(snap_path, dw, dh, opacity)
                if ov is not None:
                    self._blit_rgba(canvas, ov, dx, dy)

            elif stype == "text":
                text_val = str(src.get("text", "LIVE"))
                font_size = max(12, int(round(int(src.get("font_size", 32)) * min(sx, sy))))
                font_fam = str(src.get("font_family", "sans-bold"))
                font = self._get_font(font_fam, font_size)
                fg = _parse_hex_rgba(str(src.get("color", "#ffffff")), (255, 255, 255, 255))
                if opacity < 0.99:
                    fg = (fg[0], fg[1], fg[2], int(fg[3] * opacity))
                box_enabled = bool(src.get("box_enabled", bool(src.get("bg_color", ""))))
                bg_str = str(src.get("bg_color", ""))
                pad = max(0, int(round(int(src.get("box_padding", 10)) * min(sx, sy))))
                bbox = draw.multiline_textbbox((dx, dy), text_val, font=font)
                if box_enabled and bg_str:
                    bg_c = _parse_hex_rgba(bg_str, (15, 23, 42, 200))
                    if opacity < 0.99:
                        bg_c = (bg_c[0], bg_c[1], bg_c[2], int(bg_c[3] * opacity))
                    draw.rounded_rectangle(
                        [bbox[0] - pad, bbox[1] - pad, bbox[2] + pad, bbox[3] + pad],
                        radius=max(4, pad // 2),
                        fill=bg_c,
                    )
                draw.multiline_text((dx, dy), text_val, font=font, fill=fg)

        # 2. Live Lower-Third Banner
        if banner and not privacy and not brb:
            btxt = str(tools.get("banner_text", "")).strip()
            bf = self._get_font("sans-bold", max(22, int(30 * min(sx, sy))))
            tb = draw.textbbox((0, 0), btxt, font=bf)
            tw, th = tb[2] - tb[0], tb[3] - tb[1]
            margin_x = int(42 * sx)
            bar_h = th + int(28 * sy)
            bar_w = min(cw - margin_x * 2, tw + int(64 * sx))
            by = ch - bar_h - int(36 * sy)
            draw.rounded_rectangle([margin_x, by, margin_x + bar_w, by + bar_h], radius=10, fill=(11, 17, 30, 220))
            draw.rounded_rectangle([margin_x, by, margin_x + 8, by + bar_h], radius=4, fill=(56, 189, 248, 255))
            draw.text((margin_x + 26, by + (bar_h - th) // 2 - 2), btxt, font=bf, fill=(241, 245, 249, 255))

        # 3. Optional On-Stream Chat Overlay
        if chat_on and not privacy and not brb:
            box_w = min(int(440 * sx), cw - 40)
            box_x = cw - box_w - int(24 * sx)
            cf = self._get_font("sans-bold", max(16, int(20 * min(sx, sy))))
            mf = self._get_font("sans", max(16, int(20 * min(sx, sy))))
            recent = chat_msgs[-6:]
            y_cursor = int(28 * sy)
            for msg in recent:
                author = str(msg.get("author", "Viewer"))[:24]
                text = str(msg.get("message", ""))[:90]
                sc = str(msg.get("superchat", ""))
                line_txt = f"{author}: {text}" if not sc else f"[{sc}] {author}: {text}"
                ab = draw.textbbox((0, 0), line_txt, font=mf)
                lh = (ab[3] - ab[1]) + 14
                bg_c = (120, 53, 15, 215) if sc else (10, 14, 24, 185)
                draw.rounded_rectangle([box_x, y_cursor, box_x + box_w, y_cursor + lh], radius=8, fill=bg_c)
                acol = _parse_hex_rgba(str(msg.get("color", "#38bdf8")), (56, 189, 248, 255))
                draw.text((box_x + 12, y_cursor + 6), f"{author}: ", font=cf, fill=acol)
                aw = draw.textbbox((0, 0), f"{author}: ", font=cf)[2]
                draw.text((box_x + 12 + aw, y_cursor + 6), text[:48], font=mf, fill=(241, 245, 249, 255))
                y_cursor += lh + 6

        # 4. Starting Soon Countdown Timer
        if cd_active and not privacy and not brb:
            mins, secs = divmod(cd_rem, 60)
            time_str = f"{mins:02d}:{secs:02d}"
            label = str(tools.get("countdown_label") or "STREAM STARTING SOON").strip()
            fullscreen = bool(tools.get("countdown_fullscreen", True))
            if fullscreen:
                draw.rectangle([0, 0, cw, ch], fill=(10, 14, 24, 248))
                # Subtle accent card
                card_w, card_h = int(cw * 0.62), int(ch * 0.42)
                cx0, cy0 = (cw - card_w) // 2, (ch - card_h) // 2
                draw.rounded_rectangle(
                    [cx0, cy0, cx0 + card_w, cy0 + card_h],
                    radius=22,
                    fill=(17, 24, 39, 255),
                    outline=(56, 189, 248, 220),
                    width=3,
                )
                lf = self._get_font("sans-bold", max(26, int(44 * min(sx, sy))))
                tf = self._get_font("mono", max(54, int(124 * min(sx, sy))))
                lb = draw.textbbox((0, 0), label, font=lf)
                tb = draw.textbbox((0, 0), time_str, font=tf)
                draw.text(((cw - (lb[2] - lb[0])) // 2, cy0 + int(card_h * 0.18)), label, font=lf, fill=(56, 189, 248, 255))
                draw.text(((cw - (tb[2] - tb[0])) // 2, cy0 + int(card_h * 0.44)), time_str, font=tf, fill=(248, 250, 252, 255))
            else:
                badge_txt = f"{label}  {time_str}"
                bf = self._get_font("mono", max(20, int(28 * min(sx, sy))))
                bb = draw.textbbox((0, 0), badge_txt, font=bf)
                bw, bh = (bb[2] - bb[0]) + 40, (bb[3] - bb[1]) + 24
                bx, by = int(32 * sx), int(32 * sy)
                draw.rounded_rectangle([bx, by, bx + bw, by + bh], radius=12, fill=(15, 23, 42, 225), outline=(56, 189, 248, 255), width=2)
                draw.text((bx + 20, by + 10), badge_txt, font=bf, fill=(248, 250, 252, 255))

        # 5. BRB Screen (covers everything below)
        if brb and not privacy:
            draw.rectangle([0, 0, cw, ch], fill=(11, 16, 28, 255))
            title = str(tools.get("brb_text") or "BE RIGHT BACK").strip()
            sub = "Stream is still live — returning shortly"
            tf = self._get_font("sans-bold", max(40, int(82 * min(sx, sy))))
            sf = self._get_font("sans", max(20, int(30 * min(sx, sy))))
            tb = draw.textbbox((0, 0), title, font=tf)
            sb = draw.textbbox((0, 0), sub, font=sf)
            draw.text(((cw - (tb[2] - tb[0])) // 2, int(ch * 0.40)), title, font=tf, fill=(251, 191, 36, 255))
            draw.text(((cw - (sb[2] - sb[0])) // 2, int(ch * 0.54)), sub, font=sf, fill=(203, 213, 225, 255))

        # 6. Privacy Shield (highest priority instant panic cover)
        if privacy:
            draw.rectangle([0, 0, cw, ch], fill=(8, 10, 16, 255))
            title = str(tools.get("privacy_text") or "SCREEN HIDDEN").strip()
            sub = "Privacy Shield Active — Back in a moment"
            tf = self._get_font("sans-bold", max(40, int(76 * min(sx, sy))))
            sf = self._get_font("sans", max(20, int(28 * min(sx, sy))))
            tb = draw.textbbox((0, 0), title, font=tf)
            sb = draw.textbbox((0, 0), sub, font=sf)
            draw.text(((cw - (tb[2] - tb[0])) // 2, int(ch * 0.41)), title, font=tf, fill=(248, 113, 113, 255))
            draw.text(((cw - (sb[2] - sb[0])) // 2, int(ch * 0.54)), sub, font=sf, fill=(148, 163, 184, 255))

        return canvas.tobytes()

    def _get_current_frame(self) -> bytes:
        now = time.monotonic()
        with self._lock:
            dirty = self._dirty
            last_t = self._last_render_ts
            frame = self._frame_rgba
        if not dirty and (now - last_t) < 0.8:
            return frame

        scene, tools, chat_msgs = self._get_state()
        sig = self._asset_mtime_sig(scene, tools, chat_msgs)
        with self._lock:
            if not self._dirty and sig == self._last_asset_sig:
                self._last_render_ts = now
                return self._frame_rgba

        new_frame = self._render_now()
        with self._lock:
            self._frame_rgba = new_frame
            self._dirty = False
            self._last_asset_sig = sig
            self._last_render_ts = now
            return self._frame_rgba

    def _accept_loop(self) -> None:
        while self._running:
            try:
                conn, _ = self._srv_sock.accept()
                t = threading.Thread(
                    target=self._client_writer, args=(conn,), daemon=True, name=f"live-overlay-feed-{self.orientation}"
                )
                t.start()
            except socket.timeout:
                continue
            except OSError:
                break

    def _client_writer(self, conn: socket.socket) -> None:
        conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        dt = 1.0 / float(self.fps)
        next_tick = time.monotonic()
        with self._lock:
            self._active_clients += 1
        try:
            # Push 1 frame immediately so FFmpeg opens the rawvideo stream in <100ms
            conn.sendall(self._get_current_frame())
            while self._running:
                now = time.monotonic()
                if now < next_tick:
                    time.sleep(next_tick - now)
                next_tick += dt
                if time.monotonic() - next_tick > 0.5:
                    next_tick = time.monotonic()
                conn.sendall(self._get_current_frame())
        except OSError:
            pass
        finally:
            with self._lock:
                self._active_clients = max(0, self._active_clients - 1)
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
