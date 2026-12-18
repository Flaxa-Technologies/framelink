from __future__ import annotations

import logging
import os
import threading
import time
from pathlib import Path
from typing import Any

from .config import ASSETS_DIR

logger = logging.getLogger("stream_studio.browser")


class BrowserOverlayRenderer:
    """
    Renders real live HTML/URL browser overlay sources using Playwright headless Chromium
    into transparent PNG assets (assets/browser_<id>.png) at configurable refresh rates.
    """

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._workers: dict[str, threading.Event] = {}

    def render_once(self, source_id: str, spec: dict[str, Any]) -> Path:
        safe_id = "".join(c for c in source_id if c.isalnum() or c in ("-", "_")) or "overlay"
        out_path = ASSETS_DIR / f"browser_{safe_id}.png"
        tmp_path = ASSETS_DIR / f"browser_{safe_id}.tmp.png"
        ASSETS_DIR.mkdir(parents=True, exist_ok=True)

        w = max(64, min(1920, int(spec.get("width", 480))))
        h = max(32, min(1920, int(spec.get("height", 160))))
        url = str(spec.get("url", "") or "").strip()
        html = str(spec.get("html_content", "") or "").strip()

        if url or html:
            try:
                from playwright.sync_api import sync_playwright

                with sync_playwright() as pw:
                    browser = pw.chromium.launch(headless=True, args=["--no-sandbox", "--disable-gpu"])
                    page = browser.new_page(viewport={"width": w, "height": h})
                    if url:
                        page.goto(url, wait_until="networkidle", timeout=10000)
                    else:
                        page.set_content(html, wait_until="load")
                    # Ensure transparent background if page didn't set one explicitly
                    page.evaluate("if (!document.body.style.background) document.body.style.background = 'transparent';")
                    page.screenshot(path=str(tmp_path), omit_background=True)
                    browser.close()
                os.replace(tmp_path, out_path)
                return out_path
            except Exception as exc:
                logger.warning("Playwright render failed for %s (%s), falling back to Pillow card", safe_id, exc)

        # Fallback Pillow transparent overlay card
        from PIL import Image, ImageDraw, ImageFont

        title = str(spec.get("title") or spec.get("text") or "BROWSER OVERLAY")
        subtitle = str(spec.get("subtitle") or url or "")
        bg = str(spec.get("bg_color", "#0f172ad9"))
        fg = str(spec.get("text_color") or spec.get("color") or "#f8fafc")

        img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        draw = ImageDraw.Draw(img)
        bg_rgba = _parse_hex_rgba(bg, (15, 23, 42, 215))
        fg_rgba = _parse_hex_rgba(fg, (248, 250, 252, 255))
        draw.rounded_rectangle([(0, 0), (w - 1, h - 1)], radius=10, fill=bg_rgba, outline=(56, 189, 248, 180), width=2)
        try:
            font_title = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 24)
            font_sub = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 16)
        except OSError:
            font_title = ImageFont.load_default()
            font_sub = ImageFont.load_default()
        draw.text((18, 16), title, fill=fg_rgba, font=font_title)
        if subtitle:
            draw.text((18, 52), subtitle, fill=(148, 163, 184, 255), font=font_sub)
        img.save(tmp_path, format="PNG")
        os.replace(tmp_path, out_path)
        return out_path

    def start_live_loop(self, source_id: str, spec: dict[str, Any], fps: float = 1.0) -> None:
        self.stop_live_loop(source_id)
        url = str(spec.get("url", "") or "").strip()
        html = str(spec.get("html_content", "") or "").strip()
        if not url and not html:
            self.render_once(source_id, spec)
            return

        stop_ev = threading.Event()
        with self._lock:
            self._workers[source_id] = stop_ev

        def worker() -> None:
            safe_id = "".join(c for c in source_id if c.isalnum() or c in ("-", "_")) or "overlay"
            out_path = ASSETS_DIR / f"browser_{safe_id}.png"
            tmp_path = ASSETS_DIR / f"browser_{safe_id}.tmp.png"
            w = max(64, min(1920, int(spec.get("width", 480))))
            h = max(32, min(1920, int(spec.get("height", 160))))
            interval = 1.0 / max(0.2, min(5.0, fps))
            try:
                from playwright.sync_api import sync_playwright

                with sync_playwright() as pw:
                    browser = pw.chromium.launch(headless=True, args=["--no-sandbox", "--disable-gpu"])
                    page = browser.new_page(viewport={"width": w, "height": h})
                    if url:
                        page.goto(url, wait_until="domcontentloaded", timeout=12000)
                    else:
                        page.set_content(html, wait_until="load")
                    while not stop_ev.is_set():
                        t0 = time.monotonic()
                        page.screenshot(path=str(tmp_path), omit_background=True)
                        os.replace(tmp_path, out_path)
                        dt = time.monotonic() - t0
                        if interval > dt:
                            stop_ev.wait(interval - dt)
                    browser.close()
            except Exception as exc:
                logger.warning("Live browser worker stopped for %s: %s", safe_id, exc)
                self.render_once(source_id, spec)

        threading.Thread(target=worker, daemon=True, name=f"browser-live-{source_id}").start()

    def stop_live_loop(self, source_id: str) -> None:
        with self._lock:
            ev = self._workers.pop(source_id, None)
        if ev is not None:
            ev.set()

    def stop_all(self) -> None:
        with self._lock:
            evs = list(self._workers.values())
            self._workers.clear()
        for ev in evs:
            ev.set()


def _parse_hex_rgba(val: str, default: tuple[int, int, int, int]) -> tuple[int, int, int, int]:
    s = val.strip().lstrip("#")
    try:
        if len(s) == 6:
            return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16), 255)
        if len(s) == 8:
            return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16), int(s[6:8], 16))
    except ValueError:
        pass
    return default
