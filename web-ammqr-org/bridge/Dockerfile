# syntax=docker/dockerfile:1
#
# ammqr.org/try – disposable Wine "Bottle" session image (ammqr-bottle-session:latest).
#
# One container == one isolated browser session. The broker starts it with:
#   --network none --cap-drop ALL --security-opt no-new-privileges --pids-limit --memory --cpus
#
# Inside:
#   Xvfb :99 + openbox              headless X11 display + sleek Ammqr Obsidian window frames
#   wine64 + wine32:i386            Ubuntu 24.04 WoW64: 64-bit PE32+ and 32-bit PE32 executables
#   /opt/bottles/default-software   pre-warmed Bottle prefix (Win10 mode, corefonts + Liberation/DejaVu
#                                   sharp TrueType fonts, modern Win32 visual colors & metrics)
#   ffmpeg (x11grab -> MJPEG), python3-xlib (XTEST input), icoutils + python3-pil (.rsrc icon extraction),
#   scanner.py (live Bottles Program Scanner), launch-installed.py (live shortcut launcher)
FROM ubuntu:24.04

ARG DEBIAN_FRONTEND=noninteractive
ARG WINETRICKS_VERSION=20240105
ARG WINETRICKS_SHA256=8f28985b06e9e04b5268e2aef3429b2a0f6abd4fd12c4a30472dfe66355128fa
# Only corefonts by default; Wine 9.0's builtin 64-bit/32-bit comctl32 v6 & gdiplus are modern and WoW64-safe.
ARG PREWARM_VERBS="corefonts"
ARG STRICT_PREWARM=0

RUN dpkg --add-architecture i386 \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl cabextract xz-utils unzip fontconfig \
      wine wine64 wine32:i386 libwine libwine:i386 fonts-wine \
      fonts-liberation fonts-liberation2 fonts-dejavu-core \
      xvfb xauth x11-utils x11-apps x11-xserver-utils openbox \
      xdotool xclip pulseaudio pulseaudio-utils imagemagick ffmpeg icoutils \
      python3 python3-xlib python3-pil \
      tini procps psmisc \
 && rm -rf /var/lib/apt/lists/*

RUN curl -fsSL "https://raw.githubusercontent.com/Winetricks/winetricks/${WINETRICKS_VERSION}/src/winetricks" -o /usr/local/bin/winetricks \
 && echo "${WINETRICKS_SHA256}  /usr/local/bin/winetricks" | sha256sum -c - \
 && chmod 0755 /usr/local/bin/winetricks

# Unprivileged user (uid/gid 10001 referenced by broker/src/docker.mjs).
RUN groupadd -g 10001 wineuser \
 && useradd -m -u 10001 -g 10001 -s /bin/bash wineuser \
 && mkdir -p /opt/bottles/default-software /opt/bridge /session/upload /tmp/xdg \
 && touch /opt/prefix-template-report.txt \
 && chown -R wineuser:wineuser /opt/bottles /opt/prefix-template-report.txt /session /tmp/xdg \
 && ln -s /opt/bottles /home/wineuser/.bottles

# ---- Pre-warmed Bottle template prefix (cached above runtime scripts) ----
COPY --chmod=0755 session/prewarm.sh session/theme.reg /opt/bridge/
RUN sed -i 's/\r$//' /opt/bridge/prewarm.sh /opt/bridge/theme.reg
USER wineuser
ENV HOME=/home/wineuser
RUN /opt/bridge/prewarm.sh /opt/bottles/default-software "${PREWARM_VERBS}" "${STRICT_PREWARM}" \
 && cat /opt/prefix-template-report.txt
USER root

# ---- Runtime session agents & scripts ----
COPY --chmod=0755 session/ /opt/bridge/
RUN sed -i 's/\r$//' /opt/bridge/* && chmod 0755 /opt/bridge/*.sh /opt/bridge/*.py

USER wineuser
ENV DISPLAY=:99 \
    PREFIX_TEMPLATE=/opt/bottles/default-software \
    WINEPREFIX=/opt/bottles/default-software \
    WINEDEBUG=-all \
    WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d" \
    SCREEN_GEOMETRY=1280x800x24 \
    PULSE_SINK=ammqr_out \
    SESSION_TTL=600 \
    PREFIX_MODE=layer \
    XDG_RUNTIME_DIR=/tmp/xdg

HEALTHCHECK --interval=5s --timeout=3s --start-period=15s --retries=3 \
  CMD test -f /session/ready && xdpyinfo -display :99 >/dev/null 2>&1

ENTRYPOINT ["/usr/bin/tini", "--", "/opt/bridge/entrypoint.sh"]
