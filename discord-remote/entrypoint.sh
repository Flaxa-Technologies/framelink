#!/usr/bin/env bash
set -euo pipefail

W="${SCREEN_WIDTH:-1280}"
H="${SCREEN_HEIGHT:-720}"
D="${SCREEN_DEPTH:-24}"
PROFILE_DIR="/home/discord/profile"
mkdir -p "$PROFILE_DIR" /tmp/.X11-unix

# Clean stale Chromium locks after ungraceful container restarts
rm -f "$PROFILE_DIR/SingletonLock" "$PROFILE_DIR/SingletonCookie" "$PROFILE_DIR/SingletonSocket"

# Start virtual PulseAudio null sink (ready for future LAN audio bridge)
pulseaudio --start --exit-idle-time=-1 2>/dev/null || true
pactl load-module module-null-sink sink_name=discord_out sink_properties=device.description=Discord_Output >/dev/null 2>&1 || true
pactl set-default-sink discord_out >/dev/null 2>&1 || true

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

# Launch Discord Web in clean frameless App Mode (auto-updates, low RAM, QR login works)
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
    --window-position=0,0 \
    --window-size="${W},${H}" \
    --start-maximized \
    --autoplay-policy=no-user-gesture-required || true
  sleep 2
done
