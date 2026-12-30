#!/usr/bin/env bash
# Operates the installed Flatpak from outside, the way a desktop does. Needs a session bus, an X display, PulseAudio and ffmpeg.
set -euo pipefail
id=io.github.foidslayer1337.Lunora
bus=org.mpris.MediaPlayer2.Lunora
work=$(mktemp -d)
data="$HOME/.var/app/$id/data/lunora"
if [ -e "$data" ]; then echo "$data already exists, this test would touch it"; exit 1; fi
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=lunora
pactl set-default-sink lunora

call() { gdbus call --session --dest "$bus" --object-path /org/mpris/MediaPlayer2 --method "$@"; }
get() { call org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2.Player "$1"; }
wait_for() { # property, pattern
  for _ in $(seq 100); do
    if get "$1" 2>/dev/null | grep -qE "$2"; then return; fi
    sleep .1
  done
  echo "FAIL $1 never matched $2, it is $(get "$1")"; exit 1
}
start() { flatpak run --env=LIBGL_ALWAYS_SOFTWARE=1 "$@" & pid=$!; gdbus wait --session --timeout 20 "$bus"; }
quit() { call org.mpris.MediaPlayer2.Quit >/dev/null; wait "$pid"; }

n=0
for ext in mp3 flac ogg m4a opus wav; do
  n=$((n + 1))
  ffmpeg -loglevel error -f lavfi -i 'sine=frequency=660:duration=4' -metadata title="Lunora-$ext" -metadata artist=Test "$work/$n.$ext"
done
# A library from version 2 has to open in version 3.
mkdir -p "$data"
printf '{"lists":[{"name":"Cardio","songs":[{"id":"file://%s","title":"First","artist":"Test","duration":4},{"id":"343609555","title":"Stream","artist":"Test","duration":0}]}]}' "$work/1.mp3" > "$data/library.json"

parec --device=lunora.monitor --raw --format=s16le --channels=1 --rate=8000 --latency-msec=20 > "$work/monitor.raw" &
monitor=$!
start --filesystem="$work:ro" "$id" "$work"/1.mp3 "$work"/2.flac "$work"/3.ogg "$work"/4.m4a "$work"/5.opus "$work"/6.wav
call org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2 Identity | grep Lunora
wait_for PlaybackStatus Playing
for ext in mp3 flac ogg m4a opus wav; do
  wait_for Metadata "Lunora-$ext"
  wait_for Position '[5-9][0-9]{5}|[0-9]{7}'
  echo "PASS $ext"
  [ "$ext" = wav ] || call org.mpris.MediaPlayer2.Player.Next >/dev/null
done
call org.mpris.MediaPlayer2.Player.Previous >/dev/null
wait_for Metadata Lunora-opus
call org.mpris.MediaPlayer2.Player.PlayPause >/dev/null
wait_for PlaybackStatus Paused
main=$(pgrep -nx lunora)
echo "Memory while paused: $(awk '/^Rss/{r=$2} /^Private_Dirty/{p=$2} END{printf "%d MB, %d MB of it private data", r/1024, p/1024}' "/proc/$main/smaps_rollup")"
quit
kill "$monitor"
python3 - "$work/monitor.raw" "$data" <<'PY'
import array, json, pathlib, sys
sound = pathlib.Path(sys.argv[1]).read_bytes()
samples = array.array('h', sound[:len(sound) // 2 * 2])
assert sum(abs(s) > 200 for s in samples) > 6000, "silence"
data = pathlib.Path(sys.argv[2])
lists = json.loads((data / "playlists.json").read_text())["Playlists"]
assert [(l["Name"], [s["Name"] for s in l["Songs"]]) for l in lists] == [("Cardio", ["First", "Stream"])], lists
print("PASS sound output, playlist of version 2")
PY

# Wayland without any X server.
export WAYLAND_DISPLAY=wayland-lunora
weston --backend=headless-backend.so --renderer=gl --socket="$WAYLAND_DISPLAY" --idle-time=0 --no-config > "$work/weston.log" 2>&1 &
compositor=$!
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] && break; sleep .1; done
[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] || { cat "$work/weston.log"; exit 1; }
unset DISPLAY
start "$id"
quit
kill "$compositor"
rm -rf "$work"
echo 'PASS Wayland start and quit'
