#!/usr/bin/env bash
set -euo pipefail

W="${SCREEN_WIDTH:-1280}"
H="${SCREEN_HEIGHT:-720}"
D="${SCREEN_DEPTH:-24}"
PROFILE_DIR="/home/discord/profile"
mkdir -p "$PROFILE_DIR"

# Clean stale Chromium locks after ungraceful container restarts
rm -f "$PROFILE_DIR/SingletonLock" "$PROFILE_DIR/SingletonCookie" "$PROFILE_DIR/SingletonSocket"

# Start PulseAudio with isolated Speaker (`discord_out`) + real Virtual Mic (`discord_mic`)
pulseaudio --kill 2>/dev/null || true
sleep 0.2
pulseaudio --start --exit-idle-time=-1 --disallow-exit 2>/dev/null || true
for _ in $(seq 1 20); do
  if pactl info >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

# 1. Virtual Speaker: Discord plays friends' voice here -> bridged out on TCP :8096
pactl load-module module-null-sink \
  sink_name=discord_out \
  rate=48000 \
  channels=2 \
  sink_properties=device.description=FrameLink_Discord_Speaker >/dev/null 2>&1 || true
pactl set-default-sink discord_out >/dev/null 2>&1 || true

# 2. Virtual Microphone: TCP :8097 plays Windows Mic into `discord_mic_sink`,
#    remapped as a real non-monitor source `discord_mic` so Chromium/Discord sees it!
pactl load-module module-null-sink \
  sink_name=discord_mic_sink \
  rate=48000 \
  channels=2 \
  sink_properties=device.description=FrameLink_Mic_Pipe >/dev/null 2>&1 || true
pactl load-module module-remap-source \
  master=discord_mic_sink.monitor \
  source_name=discord_mic \
  rate=48000 \
  channels=2 \
  source_properties=device.description=FrameLink_Windows_Mic >/dev/null 2>&1 || true
pactl set-default-source discord_mic >/dev/null 2>&1 || true

# Start 2-way 48 kHz stereo PCM TCP bridge (:8096 speaker out, :8097 mic in)
python3 /usr/local/bin/audio_bridge.py &

# Start virtual X11 display
Xvfb :99 -screen 0 "${W}x${H}x${D}" -ac +extension GLX +render -noreset &
XVFB_PID=$!

for _ in $(seq 1 30); do
  if [ -S /tmp/.X11-unix/X99 ]; then
    break
  fi
  sleep 0.2
done

# Minimal window manager so Discord always stays borderless & maximized
mkdir -p /home/discord/.config/openbox
cat > /home/discord/.config/openbox/rc.xml <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <applications>
    <application class="*">
      <decor>no</decor>
      <maximized>yes</maximized>
    </application>
  </applications>
</openbox_config>
EOF

openbox &
sleep 0.5

# Start x11vnc on localhost only (websockify exposes it cleanly over HTTP/WS on 8095)
x11vnc \
  -display :99 \
  -rfbport 5900 \
  -localhost \
  -forever \
  -shared \
  -nopw \
  -noxdamage \
  -ncache 0 \
  -defer 20 \
  -wait 20 \
  -q &

# Serve noVNC over HTTP + WebSocket on port 8095
websockify --web=/usr/share/novnc 0.0.0.0:8095 127.0.0.1:5900 &

# Launch Discord Web in clean frameless App Mode with real PulseAudio mic auto-allowed
while kill -0 "$XVFB_PID" 2>/dev/null; do
  chromium \
    --app=https://discord.com/app \
    --user-data-dir="$PROFILE_DIR" \
    --no-sandbox \
    --disable-dev-shm-usage \
    --disable-gpu \
    --disable-software-rasterizer \
    --no-first-run \
    --no-default-browser-check \
    --disable-background-networking \
    --disable-sync \
    --disable-extensions \
    --use-fake-ui-for-media-stream \
    --window-position=0,0 \
    --window-size="${W},${H}" \
    --start-maximized \
    --autoplay-policy=no-user-gesture-required || true
  sleep 2
done
