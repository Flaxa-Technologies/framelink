FROM debian:bookworm-slim

ENV DEBIAN_FRONTEND=noninteractive \
    DISPLAY=:99 \
    SCREEN_WIDTH=1280 \
    SCREEN_HEIGHT=720 \
    SCREEN_DEPTH=24 \
    LANG=C.UTF-8

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    chromium \
    dbus-x11 \
    fonts-liberation \
    fonts-noto-color-emoji \
    novnc \
    openbox \
    pulseaudio \
    python3 \
    websockify \
    x11vnc \
    xdotool \
    xvfb \
    && rm -rf /var/lib/apt/lists/*

RUN mkdir -p /tmp/.X11-unix /etc/chromium/policies/managed && chmod 1777 /tmp/.X11-unix \
    && printf '{"AudioCaptureAllowed":true,"AudioCaptureAllowedUrls":["https://discord.com","https://*.discord.com"]}\n' > /etc/chromium/policies/managed/framelink_discord.json \
    && useradd -m -u 1000 -s /bin/bash discord

COPY entrypoint.sh /usr/local/bin/entrypoint.sh
COPY audio_bridge.py /usr/local/bin/audio_bridge.py
COPY index.html /usr/share/novnc/index.html
RUN chmod +x /usr/local/bin/entrypoint.sh /usr/local/bin/audio_bridge.py

USER discord
WORKDIR /home/discord

EXPOSE 8095 8096 8097 8098/udp 8099/udp
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
