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


# Hues in degrees, the rest in percent. "auto" takes the backdrop from the current cover.
LOOK = dict(auto=True, accent=155, tint=190, colour=50, light=50, glass=50)


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    with tmp.open("w", encoding="utf-8") as file:
        file.write(json.dumps(data, ensure_ascii=False))
        # Reach the disk before replacing the old file, so a power cut keeps one of the two.
        file.flush()
        os.fsync(file.fileno())
    tmp.replace(path)


def read(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or not isinstance(data.get("lists", []), list):
        raise ValueError("To nie jest biblioteka Lunory.")
    return data


def clock(seconds):
    m, s = divmod(int(max(0, seconds)), 60)
    return f"{m}:{s:02}"


class Library:
    def __init__(self, path=DATA/"library.json"):
        self.path = path
        self.state = dict(lists=[], stats={}, volume=.75, normalize=True, saver=False, discord_id="", discord_enabled=False, enabled=True,
                          eq=[0]*6, presets={}, studio=False, studio_eq=STUDIO_PRESETS["Wzorzec C"].copy(),
                          studio_presets={}, look={})
        self.notice = ""
        self.state.update(self.restore())
        look = self.state["look"] if isinstance(self.state["look"], dict) else {}
        self.state["look"] = {**LOOK, **{key: value for key, value in look.items() if key in LOOK}}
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

    def backups(self):
        """Newest first. One copy per day on which Lunora was opened with playlists."""
        return sorted((self.path.parent/"backups").glob("library-*.json"), reverse=True)

    def restore(self):
        """Read the library, or the newest good copy when the file is damaged or missing."""
        try:
            data = read(self.path)
        except FileNotFoundError:
            data = None
        except ValueError:
            # Keep the damaged file for a manual rescue. Never write over it.
            self.path.replace(self.path.with_name(f"library-damaged-{int(time.time())}.json"))
            data = None
        if data is not None:
            if data.get("lists"):
                self.protect(data)
            return data
        for copy in self.backups():
            try:
                data = read(copy)
            except (OSError, ValueError):
                continue
            save(self.path, data)
            self.notice = "Przywrócono playlisty z kopii zapasowej."
            return data
        return {}

    def protect(self, data):
        """Copy the playlists before this version of the app gets to change them."""
        copy = self.path.parent/"backups"/time.strftime("library-%Y%m%d.json")
        try:
            if not copy.exists():
                save(copy, data)
            for old in self.backups()[5:]:
                old.unlink(missing_ok=True)
        except OSError:
            pass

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
