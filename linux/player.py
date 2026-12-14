import hashlib
import threading
import time
from pathlib import Path

import gi
gi.require_version("Gst", "1.0")
gi.require_version("GstPbutils", "1.0")
from gi.repository import Gst, GstPbutils, GLib

import catalog
from library import BANDS, CACHE

Gst.init(None)
# Load this exact bundled plugin without modifying the system plugin search path.
STUDIO_PLUGIN = Gst.Plugin.load_file(str(Path(__file__).with_name("libgstlunorastudio.so").resolve()))


def background(fn, ok, fail):
    def worker():
        try:
            result = fn()
        except Exception as exc:
            GLib.idle_add(deliver, fail, exc)
        else:
            GLib.idle_add(deliver, ok, result)

    def deliver(callback, data):
        callback(data)
        return False

    threading.Thread(target=worker, daemon=True).start()


def local_song(path):
    uri = Path(path).resolve().as_uri()
    info = GstPbutils.Discoverer.new(6*Gst.SECOND).discover_uri(uri)
    if not info.get_audio_streams():
        raise ValueError("Brak ścieżki audio.")
    tags = info.get_tags()

    def tag(key, fallback):
        return tags and tags.get_string(key)[1] or fallback

    art = ""
    if tags:
        sample = tags.get_sample(Gst.TAG_IMAGE)[1] or tags.get_sample(Gst.TAG_PREVIEW_IMAGE)[1]
        if sample:
            buf = sample.get_buffer()
            if buf.get_size() <= 2_000_000:
                data = buf.extract_dup(0, buf.get_size())
                folder = CACHE/"local"
                folder.mkdir(parents=True, exist_ok=True)
                image = folder/hashlib.sha256(data).hexdigest()
                image.write_bytes(data)
                art = str(image)
    duration = info.get_duration()
    return dict(id=uri, title=tag(Gst.TAG_TITLE, Path(path).stem),
                artist=tag(Gst.TAG_ARTIST, "Plik lokalny"), image=art,
                duration=duration/Gst.SECOND if duration != Gst.CLOCK_TIME_NONE else 0)


class Player:
    def __init__(self, library, changed, notice):
        self.lib, self.changed, self.notice = library, changed, notice
        self.queue = []
        self.index = -1
        self.generation = 0
        self.active = self.ready = self.buffering = False
        self.position = self.duration = 0
        self.cache, self.waiting = {}, {}
        self.format = ""
        self.headers = {}
        self.pipe = Gst.ElementFactory.make("playbin3")
        # AUDIO | SOFT_VOLUME | BUFFERING. No video, visualizer or download cache.
        self.pipe.set_property("flags", 2 | 16 | 256)
        self.pipe.set_property("buffer-duration", 5 * Gst.SECOND)
        self.pipe.set_property("buffer-size", 256 * 1024)
        self.volume(library.state["volume"])
        # Keep the EQ in floating point. A minimum rate keeps the 15 kHz band below
        # Nyquist even for low-rate sources. Headroom is independent of the UI volume.
        self.filters = Gst.parse_bin_from_description(
            "audioconvert ! audioresample quality=8 ! audio/x-raw,format=F32LE,rate=(int)[44100,2147483647] ! "
            "volume name=headroom ! equalizer-nbands name=eq ! lunorastudio name=studio ! audioconvert", True)
        self.headroom = self.filters.get_by_name("headroom")
        self.studio = self.filters.get_by_name("studio")
        self.studio.set_property("normalize", library.state["normalize"])
        self.studio_gains = [0.]*10
        self.eq = self.filters.get_by_name("eq")
        self.eq.set_property("num-bands", len(BANDS))
        self.bands = [self.eq.get_child_by_index(i) for i in range(len(BANDS))]
        for band, freq in zip(self.bands, BANDS):
            band.set_property("freq", freq)
            # Like the phone's software EQ, use shelves at the edges and Q=1 peaks.
            band.set_property("type", 1 if freq == BANDS[0] else 2 if freq == BANDS[-1] else 0)
            band.set_property("bandwidth", freq)
        self.pipe.set_property("audio-filter", self.filters)
        self.ramp = None
        self.equalize()
        self.pipe.connect("source-setup", self.setup)
        self.bus = self.pipe.get_bus()
        self.bus.add_signal_watch()
        self.bus.connect("message", self.message)

    @property
    def song(self):
        return self.queue[self.index] if self.index >= 0 else None

    def setup(self, pipe, source):
        if source.find_property("user-agent") and self.headers.get("User-Agent"):
            source.set_property("user-agent", self.headers["User-Agent"])
        if source.find_property("extra-headers") and self.headers.get("Referer"):
            h = Gst.Structure.new_empty("headers")
            h.set_value("Referer", self.headers["Referer"])
            source.set_property("extra-headers", h)

    def equalize(self):
        state = self.lib.state
        # Always fade the inactive EQ back to unity. Never stack two saved curves.
        classic = state["enabled"] and not state["studio"]
        studio = state["enabled"] and state["studio"]
        self.target = [max(-12., min(12., g)) if classic else 0.
                       for g in state["eq"]]
        if len(self.target) != len(BANDS):
            self.target = [0.] * len(BANDS)
        self.target += [max(-20., min(20., g)) if studio else 0. for g in state["studio_eq"]]
        if not self.ready:
            self.apply_bands(self.target)
        elif self.ramp is None:
            self.ramp = GLib.timeout_add(16, self.ramp_step)

    def ramp_step(self):
        values = [b.get_property("gain") for b in self.bands] + self.studio_gains
        gains = [t if abs(t-v) <= .1 else v + .6*(t-v) for v, t in zip(values, self.target)]
        self.apply_bands(gains)
        if gains == self.target:
            self.ramp = None
            return False
        return True

    def apply_bands(self, gains):
        studio = gains[len(BANDS):]
        gains = gains[:len(BANDS)]
        if studio != self.studio_gains:
            self.studio.set_property("gains", ",".join(map(str,studio)))
            self.studio_gains = studio
        # Reduce gain before boosting bands and restore it only after cuts.
        factor = 10 ** (-max(0., *gains)/20)
        old = self.headroom.get_property("volume")
        if factor < old:
            self.headroom.set_property("volume", factor)
        for band, gain in zip(self.bands, gains):
            if band.get_property("gain") != gain:
                band.set_property("gain", gain)
        if factor > old:
            self.headroom.set_property("volume", factor)

    def volume(self, value):
        self.lib.state["volume"] = min(1., max(0., value))
        self.pipe.set_property("volume", self.lib.state["volume"])

    def lookup(self, key, callback=None):
        if key.startswith("file:"):
            if callback:
                callback((key, {}, "Plik lokalny"))
            return
        key = (key, self.lib.state["saver"])
        if key in self.cache and self.cache[key][0] > time.monotonic():
            if callback:
                callback(self.cache[key][1])
            return
        if key in self.waiting:
            if callback:
                self.waiting[key].append(callback)
            return
        self.waiting[key] = [callback] if callback else []

        def done(result):
            if not isinstance(result, Exception):
                if len(self.cache) >= 12:
                    self.cache.pop(next(iter(self.cache)))
                self.cache[key] = time.monotonic()+240, result
            for cb in self.waiting.pop(key):
                cb(result)
        background(lambda: catalog.resolve(*key), done, done)

    def stop(self):
        self.tick(warm=False)
        self.generation += 1
        self.active = self.ready = self.buffering = False
        self.position = 0
        self.format = ""
        if self.ramp is not None:
            GLib.source_remove(self.ramp)
            self.ramp = None
        # Drain pending EOS, buffering and error messages before reusing playbin.
        self.bus.set_flushing(True)
        self.pipe.set_state(Gst.State.NULL)
        self.headers = {}
        self.lib.reset()
        if self.lib.pending:
            self.lib.commit()

    def start(self, songs, index=0, shuffle=False, retry=False):
        if not 0 <= index < len(songs):
            return
        self.stop()
        self.queue, self.index = self.lib.queue(songs, index, shuffle)
        self.duration = self.song["duration"]
        self.active = True
        self.retry = retry
        self.warmed = False
        generation = self.generation
        self.notice("Łączenie…" if self.song["id"].isdigit() else "")
        self.changed()

        def resolved(result):
            if generation != self.generation:
                return
            if isinstance(result, Exception):
                self.failed()
                return
            uri, self.headers, self.format = result
            self.bus.set_flushing(False)
            self.equalize()
            self.volume(self.lib.state["volume"])
            self.pipe.set_property("uri", uri)
            self.ready = True
            self.notice("")
            self.update_state()
        self.lookup(self.song["id"], resolved)

    def update_state(self):
        if self.ready:
            self.pipe.set_state(Gst.State.PLAYING if self.active and not self.buffering else Gst.State.PAUSED)
        self.changed()

    def failed(self):
        if self.active and self.song["id"].isdigit() and not self.retry and self.ready:
            self.cache.pop((self.song["id"], self.lib.state["saver"]), None)
            self.start(self.queue, self.index, retry=True)
            return
        self.stop()
        self.notice("Nie udało się odtworzyć utworu. Sprawdź połączenie lub plik.")
        self.changed()

    def toggle(self):
        if not self.song:
            return
        if not self.ready and not self.active:
            self.start(self.queue, self.index)
            return
        self.tick()
        self.lib.reset()
        self.active = not self.active
        if not self.active and self.lib.pending:
            self.lib.commit()
        self.update_state()

    def skip(self, step):
        if self.queue:
            self.start(self.queue, (self.index+step) % len(self.queue))

    def seek(self, seconds):
        if self.ready and self.duration:
            at = max(0, min(seconds, self.duration))
            if self.pipe.seek_simple(Gst.Format.TIME, Gst.SeekFlags.FLUSH | Gst.SeekFlags.ACCURATE,
                                     int(at*Gst.SECOND)):
                self.position = at
                self.lib.reset()
                self.changed()
                return True
        return False

    def message(self, bus, msg):
        if not self.ready:
            return
        if msg.type == Gst.MessageType.ERROR:
            self.failed()
        elif msg.type == Gst.MessageType.EOS and self.active:
            if self.index+1 < len(self.queue):
                self.skip(1)
            else:
                self.stop()
                self.changed()
        elif msg.type == Gst.MessageType.BUFFERING:
            waiting = msg.parse_buffering() < 100
            if waiting != self.buffering:
                self.buffering = waiting
                self.lib.reset()
                self.update_state()
        elif msg.type == Gst.MessageType.ASYNC_DONE:
            ok, length = self.pipe.query_duration(Gst.Format.TIME)
            if ok and length > 0:
                self.duration = length/Gst.SECOND
                self.song["duration"] = self.duration
                self.changed()

    def tick(self, warm=True):
        if not self.ready or self.buffering or not self.active:
            return
        ok, pos = self.pipe.query_position(Gst.Format.TIME)
        if ok and pos >= 0:
            self.position = pos/Gst.SECOND
            self.lib.tick(self.song, self.position)
            if warm and not self.warmed and self.index+1 < len(self.queue) and self.position > 1 and (
                    0 < self.duration <= 215 or 0 < self.duration-self.position < 35):
                self.warmed = True
                self.lookup(self.queue[self.index+1]["id"])
