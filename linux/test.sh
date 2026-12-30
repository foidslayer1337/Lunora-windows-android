#!/usr/bin/env bash
set -euo pipefail
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=lunora
pactl set-default-sink lunora
id=io.github.foidslayer1337.Lunora
opts=(--env=GSK_RENDERER=cairo --env=GDK_BACKEND=x11 --env=GTK_A11Y=none)
opts+=(--env=XDG_DATA_HOME=/tmp/lunora-ci-data --env=XDG_CACHE_HOME=/tmp/lunora-ci-cache)
for ext in mp3 flac ogg m4a; do
  ffmpeg -loglevel error -f lavfi -i 'sine=frequency=660:duration=2' -metadata title="Lunora-$ext" "linux/tests/check.$ext"
done
flatpak run "${opts[@]}" --filesystem="$PWD/linux/tests:ro" --command=python3 "$id" -u "$PWD/linux/tests/library_check.py"
flatpak run "${opts[@]}" --filesystem="$PWD/linux/tests:ro" --command=python3 "$id" -u "$PWD/linux/tests/discord_check.py"
flatpak run "${opts[@]}" --filesystem="$PWD/linux/tests:ro" --command=python3 "$id" -u "$PWD/linux/tests/studio_check.py"
flatpak run "${opts[@]}" --filesystem="$PWD/linux/tests:ro" --command=python3 "$id" -u "$PWD/linux/tests/level_check.py"
parec --device=lunora.monitor --raw --format=s16le --channels=1 --rate=8000 > "$RUNNER_TEMP/monitor.raw" &
monitor=$!
timeout 300 flatpak run "${opts[@]}" --filesystem="$PWD/linux/tests:ro" --command=python3 "$id" -u "$PWD/linux/tests/installed.py"

kill "$monitor"
python3 - "$RUNNER_TEMP/monitor.raw" <<'PY'
import array, pathlib, sys
samples = array.array('h', pathlib.Path(sys.argv[1]).read_bytes())
assert sum(abs(s)>200 for s in samples)>6000
print("PASS non-silent PulseAudio output")
PY
# Launch the real desktop entry in a second sandbox and operate it from the host.
flatpak run "${opts[@]}" "$id" &
pid=$!
bus=org.mpris.MediaPlayer2.Lunora
gdbus wait --session --timeout 15 "$bus"
call() { gdbus call --session --dest "$bus" --object-path /org/mpris/MediaPlayer2 --method "$@"; }
call org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2 Identity | grep Lunora
call org.mpris.MediaPlayer2.Raise
call org.mpris.MediaPlayer2.Quit
wait "$pid"
echo 'PASS launcher, external MPRIS and quit'
# Verify native Wayland startup without DISPLAY or XWayland.
export WAYLAND_DISPLAY=wayland-lunora
weston --backend=headless-backend.so --socket="$WAYLAND_DISPLAY" --idle-time=0 --no-config >"$RUNNER_TEMP/weston.log" 2>&1 &
compositor=$!
for i in {1..100}; do
  if [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]; then break; fi
  sleep .1
done
if [ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]; then cat "$RUNNER_TEMP/weston.log"; exit 1; fi
unset DISPLAY
flatpak run --env=GDK_BACKEND=wayland --env=GTK_A11Y=none "$id" &
pid=$!
gdbus wait --session --timeout 15 "$bus"
call org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2 Identity | grep Lunora
call org.mpris.MediaPlayer2.Quit
wait "$pid"
kill "$compositor"
echo 'PASS Wayland startup and shutdown'
