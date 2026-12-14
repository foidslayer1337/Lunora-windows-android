"""Data shared by the GTK window and the audio session. Times in seconds."""
import json
import os
import random
import time
from pathlib import Path

DATA = Path(os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share") / "lunora"
CACHE = Path(os.environ.get("XDG_CACHE_HOME") or Path.home()/".cache") / "lunora"
BANDS = [60, 150, 400, 1000, 2400, 15000]
STUDIO_PRESETS = {"Wzorzec C": [14.9,10.9,15.5,-14.3,1.5,2.5,-5.5,-1.1,3.2,7.6],
                  "Płasko": [0]*10}
PRESETS = {"Płasko": [0]*6, "Bas": [6,4,1,0,-1,0], "Wokal": [-3,-2,2,4,3,0],
           "Hip-hop": [5,3,-2,1,-1,4], "Pełnia": [3,2,0,-1,0,1], "Głęboki bas": [7,5,1,0,1,2],
           "Elektronika": [5,3,-2,0,3,5], "Rock": [4,2,-1,-2,2,4]}


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    tmp.replace(path)


def clock(seconds):
    m, s = divmod(int(max(0, seconds)), 60)
    return f"{m}:{s:02}"


class Library:
    def __init__(self, path=DATA/"library.json"):
        self.path = path
        self.state = dict(lists=[], stats={}, volume=.75, normalize=True, saver=False, discord_id="", discord_enabled=False, enabled=True,
                          eq=[0]*6, presets={}, studio=False, studio_eq=STUDIO_PRESETS["Wzorzec C"].copy(),
                          studio_presets={})
        if path.exists():
            self.state.update(json.loads(path.read_text(encoding="utf-8")))
        if len(self.state["studio_eq"]) != 10:
            self.state["studio_eq"] = STUDIO_PRESETS["Wzorzec C"].copy()
        # A custom preset on a previous version could use a new built-in name.
        custom = self.state["presets"]
        for key in list(custom):
            if key in PRESETS:
                name = key + " (własny)"
                while name in custom:
                    name += " +"
                custom[name] = custom.pop(key)
        self.lists = self.state["lists"]
        self.stats = self.state["stats"]
        self.pending = 0
        self.reset()

    def commit(self):
        save(self.path, self.state)
        self.pending = 0

    def create(self, name, source=None):
        playlist = dict(name=name, songs=[], missing=[], source=source, shuffle=False)
        self.lists.append(playlist)
        self.commit()
        return playlist

    def add(self, playlist, songs):
        known = {s["id"] for s in playlist["songs"]}
        for song in songs:
            if song["id"] not in known:
                playlist["songs"].append(song)
                known.add(song["id"])
        self.commit()

    def queue(self, songs, index, shuffle):
        order = list(songs)
        if shuffle:
            first = order.pop(index)
            random.shuffle(order)
            order.insert(0, first)
            index = 0
        return order, index

    def reset(self):
        self.sample = None

    def tick(self, song, position, now=None):
        now = time.monotonic() if now is None else now
        last = self.sample
        self.sample = position, now
        if not last:
            return
        delta, elapsed = position-last[0], now-last[1]
        if not (0 < delta <= elapsed + .45 and 0 < elapsed < 5):
            return
        heard = min(delta, elapsed+.05)
        entry = self.stats.setdefault(song["id"], dict(song=song, seconds=0))
        entry["seconds"] += heard
        self.pending += heard
        if self.pending >= 15:
            self.commit()

    def ranking(self):
        return sorted(self.stats.values(), key=lambda e: -e["seconds"])
