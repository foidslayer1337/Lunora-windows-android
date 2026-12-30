#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
id=io.github.foidslayer1337.Lunora
dir=$(mktemp -d)
app="$dir/build/files"
lib="$app/lib/lunora"
plugins="$lib/catalog/lunora/yt_dlp_plugins/extractor"
mkdir -p "$app/bin" "$plugins" "$app/share/applications" "$app/share/icons/hicolor/scalable/apps"
cp linux/*.py linux/*.css "$lib/"
cc -std=c11 -O3 -fPIC -shared -Wall -Wextra -Werror=incompatible-pointer-types \
    linux/studio.c -o "$lib/libgstlunorastudio.so" \
    $(pkg-config --cflags --libs gstreamer-audio-1.0) -lm -Wl,-z,defs
cp app/src/main/assets/catalog/lunora_catalog.py "$plugins/"
cp linux/lunora.svg "$app/share/icons/hicolor/scalable/apps/$id.svg"
cp linux/lunora.desktop "$app/share/applications/$id.desktop"
printf '%s\n' '#!/bin/sh' 'export MALLOC_ARENA_MAX=2' 'exec python3 -B /app/lib/lunora/main.py "$@"' > "$app/bin/lunora"
chmod 755 "$app/bin/lunora"
release=https://github.com/yt-dlp/yt-dlp/releases/download/2026.11.23
curl -fsSL --retry 3 "$release/yt-dlp" -o "$lib/yt-dlp"
curl -fsSL --retry 3 "$release/SHA2-256SUMS" -o "$dir/checksums"
(cd "$lib" && grep -E ' [ *]?yt-dlp$' "$dir/checksums" | sha256sum -c -)
# Unpacked modules can keep their bytecode between runs. Python recompiles a zip every time.
mkdir "$lib/resolver"
python3 -m zipfile -e "$lib/yt-dlp" "$lib/resolver"
rm "$lib/yt-dlp"
cat > "$dir/build/metadata" <<EOF
[Application]
name=$id
runtime=org.gnome.Platform/x86_64/50
sdk=org.gnome.Sdk/x86_64/50
command=lunora

[Context]
shared=network;ipc;
sockets=wayland;fallback-x11;pulseaudio;
filesystems=xdg-music:ro;xdg-run/discord-ipc-0:ro;xdg-run/app/com.discordapp.Discord/discord-ipc-0:ro;

[Environment]
GSK_RENDERER=cairo
GDK_DISABLE=gl,vulkan

[Session Bus Policy]
org.mpris.MediaPlayer2.Lunora=own
EOF
flatpak build-finish --command=lunora "$dir/build"
flatpak build-export "$dir/repo" "$dir/build" stable
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo "$dir/repo" Lunora-Linux-2.5.0-x86_64.flatpak "$id" stable
sha256sum Lunora-Linux-2.5.0-x86_64.flatpak
