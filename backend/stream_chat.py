from __future__ import annotations

import json
import logging
import random
import re
import socket
import ssl
import threading
import time
import urllib.error
import urllib.request
from collections import deque
from typing import Any, Callable

logger = logging.getLogger("stream_studio.chat")

USER_AGENT = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"
)


def _extract_youtube_url(target: str) -> str:
    t = target.strip()
    if not t:
        return ""
    if t.startswith("http://") or t.startswith("https://"):
        return t
    if t.startswith("@"):
        return f"https://www.youtube.com/{t}/live"
    if re.fullmatch(r"[A-Za-z0-9_-]{11}", t):
        return f"https://www.youtube.com/watch?v={t}"
    return f"https://www.youtube.com/@{t.lstrip('@')}/live"


def _extract_twitch_channel(target: str) -> str:
    t = target.strip().lower()
    t = re.sub(r"^https?://(www\.)?twitch\.tv/", "", t)
    t = t.lstrip("#@").split("/")[0].split("?")[0]
    return re.sub(r"[^a-z0-9_]", "", t)


def _runs_to_text(runs: list[dict[str, Any]]) -> str:
    parts: list[str] = []
    for r in runs:
        if "text" in r:
            parts.append(str(r["text"]))
        elif "emoji" in r:
            em = r["emoji"]
            shortcuts = em.get("shortcuts") or []
            if shortcuts:
                parts.append(str(shortcuts[0]))
            else:
                parts.append(str(em.get("emojiId", "")))
    return "".join(parts).strip()


def _author_color(name: str, is_owner: bool = False, is_mod: bool = False, is_member: bool = False) -> str:
    if is_owner:
        return "#fbbf24"
    if is_mod:
        return "#60a5fa"
    if is_member:
        return "#4ade80"
    palette = ["#38bdf8", "#a78bfa", "#f472b6", "#34d399", "#fb923c", "#facc15", "#2dd4bf", "#818cf8"]
    return palette[sum(ord(c) for c in name) % len(palette)]


class LiveChatManager:
    """
    Fetches live stream chat in real time with ZERO API keys or OAuth required:
      - YouTube Live: public InnerTube live_chat continuation API (+ live viewer count & title)
      - Twitch: anonymous read-only IRC over TLS (irc.chat.twitch.tv:6697)
    """

    def __init__(self, on_message: Callable[[], None] | None = None) -> None:
        self._lock = threading.Lock()
        self._messages: deque[dict[str, Any]] = deque(maxlen=120)
        self._seen_ids: deque[str] = deque(maxlen=400)
        self._seq: int = 0
        self._on_message = on_message

        self._connected: bool = False
        self._connecting: bool = False
        self._platform: str = "youtube"
        self._target: str = ""
        self._title: str = ""
        self._viewer_count: int = 0
        self._error: str = ""

        self._stop_ev = threading.Event()
        self._worker: threading.Thread | None = None

    def connect(self, platform: str, target: str) -> dict[str, Any]:
        plat = platform.strip().lower()
        tgt = target.strip()
        if not tgt:
            raise ValueError("Please enter a YouTube Live URL / Video ID / @handle or Twitch channel")
        if plat not in ("youtube", "twitch"):
            if "twitch.tv" in tgt.lower():
                plat = "twitch"
            else:
                plat = "youtube"

        self.disconnect()
        with self._lock:
            self._platform = plat
            self._target = tgt
            self._title = ""
            self._viewer_count = 0
            self._error = ""
            self._connecting = True
            self._connected = False
            self._stop_ev = threading.Event()
            stop_ev = self._stop_ev

        fn = self._youtube_loop if plat == "youtube" else self._twitch_loop
        self._worker = threading.Thread(target=fn, args=(tgt, stop_ev), daemon=True, name=f"live-chat-{plat}")
        self._worker.start()
        return self.get_state()

    def disconnect(self) -> dict[str, Any]:
        self._stop_ev.set()
        w = self._worker
        if w is not None and w.is_alive():
            w.join(timeout=1.5)
        with self._lock:
            self._connected = False
            self._connecting = False
            self._error = ""
        return self.get_state()

    def clear_messages(self) -> dict[str, Any]:
        with self._lock:
            self._messages.clear()
            self._seen_ids.clear()
        if self._on_message:
            self._on_message()
        return self.get_state()

    def push_message(
        self,
        author: str,
        message: str,
        badge: str = "",
        color: str = "",
        superchat: str = "",
        msg_id: str = "",
    ) -> dict[str, Any]:
        text = message.strip()
        if not text and not superchat:
            return {}
        with self._lock:
            if msg_id:
                if msg_id in self._seen_ids:
                    return {}
                self._seen_ids.append(msg_id)
            self._seq += 1
            item = {
                "seq": self._seq,
                "author": author.strip() or "Viewer",
                "message": text,
                "badge": badge,
                "color": color or _author_color(author),
                "superchat": superchat,
                "ts": time.strftime("%H:%M:%S"),
            }
            self._messages.append(item)
        if self._on_message:
            self._on_message()
        return item

    def get_messages(self, limit: int = 40) -> list[dict[str, Any]]:
        with self._lock:
            if limit <= 0:
                return list(self._messages)
            return list(self._messages)[-limit:]

    def get_state(self, msg_limit: int = 40) -> dict[str, Any]:
        with self._lock:
            msgs = list(self._messages)[-msg_limit:] if msg_limit > 0 else list(self._messages)
            return {
                "connected": self._connected,
                "connecting": self._connecting,
                "platform": self._platform,
                "target": self._target,
                "title": self._title,
                "viewer_count": self._viewer_count,
                "latest_seq": self._seq,
                "error": self._error,
                "messages": msgs,
            }

    # ------------------------------------------------------------------
    # YouTube Live Chat Worker (Zero API Key)
    # ------------------------------------------------------------------
    def _http_get(self, url: str, timeout: float = 10.0) -> str:
        req = urllib.request.Request(
            url,
            headers={
                "User-Agent": USER_AGENT,
                "Accept-Language": "en-US,en;q=0.9",
                "Cookie": "CONSENT=YES+cb.20240101-00-p0.en+FX+999;",
            },
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.read().decode("utf-8", errors="replace")

    def _http_post_json(self, url: str, payload: dict[str, Any], timeout: float = 10.0) -> dict[str, Any]:
        data = json.dumps(payload).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=data,
            headers={
                "User-Agent": USER_AGENT,
                "Content-Type": "application/json",
                "Accept-Language": "en-US,en;q=0.9",
            },
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return json.loads(resp.read().decode("utf-8", errors="replace"))

    def _bootstrap_youtube(self, watch_url: str) -> tuple[str, str, str, str, int]:
        html = self._http_get(watch_url, timeout=12.0)
        key_m = re.search(r'"INNERTUBE_API_KEY"\s*:\s*"([^"]+)"', html)
        ver_m = re.search(r'"clientVersion"\s*:\s*"([^"]+)"', html)
        title_m = re.search(r'<title>(.*?)</title>', html, re.S)
        title = title_m.group(1).replace(" - YouTube", "").strip() if title_m else ""

        viewers = 0
        vm = re.search(r'"concurrentViewers"\s*:\s*"(\d+)"', html)
        if vm:
            viewers = int(vm.group(1))
        else:
            vm2 = re.search(r'"viewCount"\s*:\s*\{\s*"videoViewCountRenderer"\s*:\s*\{\s*"viewCount"\s*:\s*\{\s*"runs"\s*:\s*\[\s*\{\s*"text"\s*:\s*"([\d,]+)"', html)
            if vm2:
                viewers = int(vm2.group(1).replace(",", ""))

        # Extract initial live chat continuation token
        cont = ""
        for pat in (
            r'"liveChatRenderer".{0,1500}?"continuation"\s*:\s*"([^"]+)"',
            r'"reloadContinuationData"\s*:\s*\{\s*"continuation"\s*:\s*"([^"]+)"',
            r'"invalidationContinuationData"\s*:\s*\{[^}]*"continuation"\s*:\s*"([^"]+)"',
            r'"timedContinuationData"\s*:\s*\{[^}]*"continuation"\s*:\s*"([^"]+)"',
        ):
            m = re.search(pat, html, re.S)
            if m:
                cont = m.group(1)
                break

        # If watch page didn't embed the live chat continuation, try live_chat popup directly
        if not cont:
            vid_m = re.search(r'"videoId"\s*:\s*"([A-Za-z0-9_-]{11})"', html)
            if vid_m:
                chat_html = self._http_get(f"https://www.youtube.com/live_chat?v={vid_m.group(1)}", timeout=12.0)
                if not key_m:
                    key_m = re.search(r'"INNERTUBE_API_KEY"\s*:\s*"([^"]+)"', chat_html)
                if not ver_m:
                    ver_m = re.search(r'"clientVersion"\s*:\s*"([^"]+)"', chat_html)
                for pat in (
                    r'"invalidationContinuationData"\s*:\s*\{[^}]*"continuation"\s*:\s*"([^"]+)"',
                    r'"timedContinuationData"\s*:\s*\{[^}]*"continuation"\s*:\s*"([^"]+)"',
                    r'"reloadContinuationData"\s*:\s*\{\s*"continuation"\s*:\s*"([^"]+)"',
                ):
                    m = re.search(pat, chat_html, re.S)
                    if m:
                        cont = m.group(1)
                        break

        if not key_m or not cont:
            raise RuntimeError("Live chat not found (is the YouTube stream live & chat enabled?)")
        return key_m.group(1), (ver_m.group(1) if ver_m else "2.20250101.00.00"), cont, title, viewers

    def _youtube_loop(self, target: str, stop_ev: threading.Event) -> None:
        watch_url = _extract_youtube_url(target)
        try:
            api_key, client_ver, cont, title, viewers = self._bootstrap_youtube(watch_url)
        except Exception as exc:
            logger.warning("YouTube live chat connect failed: %s", exc)
            with self._lock:
                self._connecting = False
                self._connected = False
                self._error = str(exc)
            return

        with self._lock:
            self._connecting = False
            self._connected = True
            self._title = title
            self._viewer_count = viewers
            self._error = ""
        logger.info("Connected to YouTube Live Chat: %s (%s)", watch_url, title)

        api_url = f"https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?key={api_key}"
        last_viewer_poll = time.monotonic()
        first_batch = True

        while not stop_ev.is_set():
            payload = {
                "context": {
                    "client": {
                        "clientName": "WEB",
                        "clientVersion": client_ver,
                        "hl": "en",
                        "gl": "US",
                    }
                },
                "continuation": cont,
            }
            wait_sec = 2.0
            try:
                data = self._http_post_json(api_url, payload, timeout=12.0)
                lcr = data.get("continuationContents", {}).get("liveChatContinuation", {})

                # Update next continuation token
                next_cont = ""
                for c_item in lcr.get("continuations", []):
                    for ck in ("invalidationContinuationData", "timedContinuationData", "reloadContinuationData"):
                        cd = c_item.get(ck)
                        if cd and cd.get("continuation"):
                            next_cont = str(cd["continuation"])
                            tms = int(cd.get("timeoutMs", 2000))
                            wait_sec = max(1.0, min(5.0, tms / 1000.0))
                            break
                    if next_cont:
                        break
                if next_cont:
                    cont = next_cont

                actions = lcr.get("actions", [])
                # On initial load, keep only the last 12 historical messages so HUD doesn't flood
                if first_batch and len(actions) > 12:
                    actions = actions[-12:]
                first_batch = False

                for act in actions:
                    item = act.get("addChatItemAction", {}).get("item", {})
                    if not item:
                        continue
                    if "liveChatTextMessageRenderer" in item:
                        r = item["liveChatTextMessageRenderer"]
                        mid = str(r.get("id", ""))
                        author = str(r.get("authorName", {}).get("simpleText", "Viewer"))
                        text = _runs_to_text(r.get("message", {}).get("runs", []))
                        badges = r.get("authorBadges", [])
                        is_owner = False
                        is_mod = False
                        is_member = False
                        badge_txt = ""
                        for b in badges:
                            br = b.get("liveChatAuthorBadgeRenderer", {})
                            itype = str(br.get("icon", {}).get("iconType", ""))
                            if itype == "OWNER":
                                is_owner = True
                                badge_txt = "OWNER"
                            elif itype == "MODERATOR":
                                is_mod = True
                                badge_txt = badge_txt or "MOD"
                            elif "customThumbnail" in br:
                                is_member = True
                                badge_txt = badge_txt or "MEM"
                        self.push_message(
                            author=author,
                            message=text,
                            badge=badge_txt,
                            color=_author_color(author, is_owner, is_mod, is_member),
                            msg_id=mid,
                        )
                    elif "liveChatPaidMessageRenderer" in item:
                        r = item["liveChatPaidMessageRenderer"]
                        mid = str(r.get("id", ""))
                        author = str(r.get("authorName", {}).get("simpleText", "Supporter"))
                        amount = str(r.get("purchaseAmountText", {}).get("simpleText", "SuperChat"))
                        text = _runs_to_text(r.get("message", {}).get("runs", []))
                        self.push_message(
                            author=author,
                            message=text or "(Super Chat)",
                            badge="SUPER",
                            color="#fbbf24",
                            superchat=amount,
                            msg_id=mid,
                        )
                    elif "liveChatMembershipItemRenderer" in item:
                        r = item["liveChatMembershipItemRenderer"]
                        mid = str(r.get("id", ""))
                        author = str(r.get("authorName", {}).get("simpleText", "Member"))
                        hdr = _runs_to_text(r.get("headerSubtext", {}).get("runs", [])) or "Joined Membership!"
                        self.push_message(
                            author=author,
                            message=hdr,
                            badge="NEW MEM",
                            color="#4ade80",
                            superchat="MEMBER",
                            msg_id=mid,
                        )

                # Refresh concurrent viewer count every ~30s
                if time.monotonic() - last_viewer_poll > 30.0:
                    last_viewer_poll = time.monotonic()
                    try:
                        h2 = self._http_get(watch_url, timeout=8.0)
                        vm = re.search(r'"concurrentViewers"\s*:\s*"(\d+)"', h2)
                        if vm:
                            with self._lock:
                                self._viewer_count = int(vm.group(1))
                    except Exception:
                        pass

                with self._lock:
                    self._error = ""
            except Exception as exc:
                logger.warning("YouTube live chat poll error: %s", exc)
                with self._lock:
                    self._error = f"Chat poll retry: {exc}"
                wait_sec = 4.0

            stop_ev.wait(wait_sec)

        with self._lock:
            self._connected = False
            self._connecting = False

    # ------------------------------------------------------------------
    # Twitch Read-Only Anonymous IRC Worker (Zero Login)
    # ------------------------------------------------------------------
    def _twitch_loop(self, target: str, stop_ev: threading.Event) -> None:
        chan = _extract_twitch_channel(target)
        if not chan:
            with self._lock:
                self._connecting = False
                self._error = "Invalid Twitch channel name"
            return

        nick = f"justinfan{random.randint(10000, 99999)}"
        while not stop_ev.is_set():
            sock: ssl.SSLSocket | None = None
            try:
                raw = socket.create_connection(("irc.chat.twitch.tv", 6697), timeout=10.0)
                ctx = ssl.create_default_context()
                sock = ctx.wrap_socket(raw, server_hostname="irc.chat.twitch.tv")
                sock.settimeout(2.0)
                sock.sendall(
                    (
                        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n"
                        f"NICK {nick}\r\n"
                        f"JOIN #{chan}\r\n"
                    ).encode("utf-8")
                )
                with self._lock:
                    self._connecting = False
                    self._connected = True
                    self._title = f"twitch.tv/{chan}"
                    self._error = ""

                buf = ""
                while not stop_ev.is_set():
                    try:
                        chunk = sock.recv(4096)
                        if not chunk:
                            break
                        buf += chunk.decode("utf-8", errors="replace")
                        while "\r\n" in buf:
                            line, buf = buf.split("\r\n", 1)
                            if line.startswith("PING"):
                                sock.sendall(line.replace("PING", "PONG", 1).encode("utf-8") + b"\r\n")
                                continue
                            if " PRIVMSG #" in line:
                                self._parse_twitch_privmsg(line)
                    except socket.timeout:
                        continue
            except Exception as exc:
                logger.warning("Twitch IRC error: %s", exc)
                with self._lock:
                    self._connecting = False
                    self._connected = False
                    self._error = f"Twitch reconnect: {exc}"
            finally:
                if sock is not None:
                    try:
                        sock.close()
                    except OSError:
                        pass
            if not stop_ev.is_set():
                stop_ev.wait(3.0)

        with self._lock:
            self._connected = False
            self._connecting = False

    def _parse_twitch_privmsg(self, line: str) -> None:
        tags: dict[str, str] = {}
        rest = line
        if rest.startswith("@"):
            tag_part, rest = rest[1:].split(" ", 1)
            for kv in tag_part.split(";"):
                if "=" in kv:
                    k, v = kv.split("=", 1)
                    tags[k] = v
        m = re.search(r"PRIVMSG #[^ ]+ :(.*)$", rest)
        if not m:
            return
        text = m.group(1).strip()
        author = tags.get("display-name") or rest.split("!")[0].lstrip(":")
        color = tags.get("color", "")
        badges = tags.get("badges", "")
        badge_txt = ""
        if "broadcaster" in badges:
            badge_txt = "HOST"
        elif "moderator" in badges:
            badge_txt = "MOD"
        elif "vip" in badges:
            badge_txt = "VIP"
        elif "subscriber" in badges:
            badge_txt = "SUB"
        self.push_message(
            author=author,
            message=text,
            badge=badge_txt,
            color=color if color.startswith("#") else _author_color(author),
            msg_id=tags.get("id", ""),
        )
