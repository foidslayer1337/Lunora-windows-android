#!/usr/bin/env bash
# Builds Lunora and packs it as a Flatpak bundle.
set -euo pipefail
cd "$(dirname "$0")/.."
id=io.github.foidslayer1337.Lunora
version=$(sed -n 's/^version = "\(.*\)"/\1/p' player/Cargo.toml | head -1)
bundle="Lunora-Linux-$version-x86_64.flatpak"
cargo build --release --locked --manifest-path player/Cargo.toml
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
app="$dir/build/files"
install -Dm755 "${CARGO_TARGET_DIR:-player/target}/release/lunora" "$app/bin/lunora"
install -Dm644 linux/lunora.svg "$app/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 linux/lunora.desktop "$app/share/applications/$id.desktop"
install -Dm644 player/assets/Inter-LICENSE.txt "$app/share/licenses/$id/Inter-LICENSE.txt"
cat > "$dir/build/metadata" <<END
[Application]
name=$id
runtime=org.freedesktop.Platform/x86_64/25.08
sdk=org.freedesktop.Sdk/x86_64/25.08
command=lunora

[Context]
shared=network;ipc;
sockets=wayland;fallback-x11;pulseaudio;
devices=dri;
filesystems=xdg-music:ro;xdg-run/discord-ipc-0:ro;xdg-run/app/com.discordapp.Discord/discord-ipc-0:ro;

[Session Bus Policy]
org.mpris.MediaPlayer2.Lunora=own
END
flatpak build-finish --command=lunora "$dir/build"
flatpak build-export "$dir/repo" "$dir/build" stable
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$dir/repo" "$bundle" "$id" stable
sha256sum "$bundle"
