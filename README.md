# FrameLink

**Lightweight Dual-PC Headless Streaming & Capture Studio for Ubuntu Server + Native Windows Client.**

Offload 100% of video capture, scene composition, recording, and RTMP broadcasting to a dedicated headless Ubuntu PC while controlling everything from a zero-bloat native Rust Windows app (or modern web console) — with **on-game click-through live chat**, **zero-drop live overlay switching**, and **stream-safe USB capture recovery**.

---

## Key Features

- **Native Windows Installer (`FrameLinkSetup.exe`) & Auto-Updater**
  - Installs cleanly on Windows with Start Menu + Desktop shortcuts and built-in **GitHub Releases Auto-Updater**.
  - Includes a **First-Time Ubuntu SSH Auto-Setup Wizard** — connect via SSH, pick your connected HDMI/USB capture card from detected Linux devices, and auto-install/start the Ubuntu server with automatic LAN IP detection.
- **Zero-Drop Live Scene & Overlay Compositor**
  - Toggle images ("Stream Starting Soon"), text, browser widgets, backgrounds, or switch scenes **mid-stream** without disconnecting RTMP.
  - **Stream-Safe Capture Refresh** — unplugging, replugging, or refreshing a loose USB capture card keeps your livestream online via a persistent Matroska ingest hub.
- **On-Game Live Chat HUD & Streamer Tools**
  - **Zero-API-Key Live Chat** for YouTube Live (`URL`, `Video ID`, or `@channel/live`) and Twitch (anonymous TLS IRC).
  - Always-on-top, transparent, **Click-Through Windows Game Overlay** (`Ctrl+Shift+C` toggle, `Ctrl+Shift+L` lock/unlock) with optional Mini Live Stats bar.
  - Instant mid-stream **BRB Screen** (with auto-mute), **Privacy Shield**, **Starting Soon Countdown Timer**, **Live Ticker Banner**, and **Highlight Markers (`Ctrl+Shift+K`)**.
- **Flexible Recording & Post-Recording Compression**
  - Real-time `x264` sharp recording, Intel VAAPI (`h264_vaapi`) hardware encoding, or raw MJPEG passthrough with a built-in **Offline `libx264` Compressor** and low-disk storage warnings.
- **Windows Audio Router (Mic + Desktop Y-Splitter)**
  - Stream your Windows microphone directly to Ubuntu over LAN, and clone desktop audio via WASAPI Loopback to your HDMI capture output without losing headphone audio.
- **Dedicated 16:9 Landscape & 9:16 Vertical Studio**
  - Independent horizontal and portrait canvases, crop controls, and dual RTMP targets.

---

## Quick Start

### Option 1: Windows Installer (Recommended)
1. Download **`FrameLinkSetup.exe`** from [GitHub Releases](https://github.com/Flaxa-Technologies/framelink/releases/latest).
2. Run `FrameLinkSetup.exe` — choose your install folder, then follow the built-in **Ubuntu Setup Wizard** to either connect to an existing server or automatically set up your Ubuntu PC over SSH.

### Option 2: Manual Ubuntu Server Install
```bash
git clone https://github.com/Flaxa-Technologies/framelink.git ~/framelink
cd ~/framelink
chmod +x deploy/install_server.sh
./deploy/install_server.sh --video /dev/video0 --port 8090
```
Then open `http://<your-ubuntu-ip>:8090` in any browser or connect with **FrameLink** on Windows.

---

## Architecture

- **`backend/`** — Python FastAPI server, persistent `MatroskaIngestHub`, `LiveOverlayBridge` (real-time RGBA compositor), `LiveChatManager` (YouTube + Twitch), `AudioStreamBridge` (WASAPI LAN audio), Intel VAAPI / `libx264` pipelines.
- **`frontend/`** — Redesigned dark broadcast console (React + TypeScript + Tailwind CSS) served directly at `:8090`.
- **`native-client-rust/`** — Lightweight native Windows client (`FrameLink.exe`) and Windows installer (`FrameLinkSetup.exe`) built with Rust + `egui`/`eframe`.
- **`deploy/`** — Universal Ubuntu installer (`install_server.sh`) and `systemd` service templates.

---

*Built by **Flaxa Studios**.*
