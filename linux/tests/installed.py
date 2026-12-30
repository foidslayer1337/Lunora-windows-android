import sys
import time
import traceback
import wave
import math
import struct
from pathlib import Path
sys.path.insert(0, "/app/lib/lunora")
import main
import catalog
from library import Library, CACHE
from gi.repository import GLib, Gst, Gtk, Gio

errors = []
def exception(*args):
    traceback.print_exception(*args)
    errors.append(args)
sys.excepthook = exception


def wait(check, timeout=8):
    deadline = time.monotonic()+timeout
    while True:
        while GLib.MainContext.default().iteration(False):
            pass
        assert not errors, "GTK exception"
        if check():
            return
        assert time.monotonic() < deadline, (w.status.get_text(), p.position, p.ready, p.buffering)
        time.sleep(.02)


def sleep(seconds):
    until = time.monotonic()+seconds
    wait(lambda: time.monotonic() >= until)


def sound(name, length, hz=440):
    path = CACHE/name
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "w") as wav:
        wav.setparams((1,2,44100,0,"NONE",""))
        wav.writeframes(b"".join(struct.pack("<h",int(9000*math.sin(i*hz*math.tau/44100)))
                                for i in range(int(length*44100))))
    return str(path)



def click(parent, title):
    def locate(widget):
        if isinstance(widget, Gtk.Button) and widget.get_tooltip_text()==title:
            return widget
        child = widget.get_first_child()
        while child:
            found = locate(child)
            if found:
                return found
            child = child.get_next_sibling()
    item = locate(parent)
    assert item and item.get_sensitive(),title
    item.emit("clicked")
    sleep(.1)


def dialog():
    return next(d for d in Gtk.Window.list_toplevels() if d.get_transient_for()==w and d.get_visible())


def enter(text):
    d = dialog()
    field = d.get_child().get_first_child().get_next_sibling()
    field.set_text(text)
    field.emit("activate")
    sleep(.1)


def dbus(action, args=None, iface="org.mpris.MediaPlayer2.Player"):
    bus = w.remote.bus
    result = []
    def reply(conn, res):
        result.append(conn.call_finish(res))
    bus.call("org.mpris.MediaPlayer2.Lunora", "/org/mpris/MediaPlayer2", iface, action, args,
             None, Gio.DBusCallFlags.NONE, 3000, None, reply)
    wait(lambda: result)
    return result[0].unpack()

app = main.App()
assert app.register(None)
app.activate()
w = app.window
p = w.player
lib = w.lib
sleep(.5)
print("PASS startup", w.get_width(),w.get_height(),next(l for l in Path("/proc/self/status").read_text().splitlines() if l.startswith("VmRSS:")))
assert w.remote
for key, nav in w.nav.items():
    nav.emit("clicked")
    assert w.page == key
    sleep(.1)
print("PASS navigation")
a,b = sound("alpha.wav",6),sound("beta.wav",4,1000)
w.open_files([a,b])
wait(lambda: p.position > .5)
assert 5.9 < p.duration < 6.1 and len(w.results)==2
print("PASS local audio",p.position,p.duration)
w.toggle.emit("clicked")
paused = p.position
sleep(.5)
assert not p.active and p.position == paused
w.progress.emit("change-value",Gtk.ScrollType.JUMP,500.)
assert abs(p.position-3)<.1
w.toggle.emit("clicked")
wait(lambda: p.position > 3.2)
assert lib.ranking()[0]["seconds"] < 2
w.next.emit("clicked")
wait(lambda: p.index==1 and p.position>.15)
w.prev.emit("clicked")
wait(lambda: p.index==0 and p.position>.15)
assert p.seek(5.6)
wait(lambda: p.index==1 and p.position>.15)
w.volume.set_value(42)
w.mute.emit("clicked")
assert p.pipe.get_property("volume")==0
w.mute.emit("clicked")
assert abs(p.pipe.get_property("volume")-.42)<.001
print("PASS pause resume seek volume mute next previous auto-advance")

props = dbus("GetAll",GLib.Variant("(s)",("org.mpris.MediaPlayer2.Player",)), "org.freedesktop.DBus.Properties")[0]
assert props["PlaybackStatus"]=="Playing" and props["Metadata"]["xesam:title"]=="beta"
dbus("Pause")
assert not p.active
dbus("Seek", GLib.Variant("(x)",(1000000,)))
assert p.position > 1
dbus("Play")
assert p.active
dbus("Previous")
wait(lambda: p.index==0 and p.position>.1)
dbus("Next")
wait(lambda: p.index==1 and p.position>.1)
dbus("Stop")
assert not p.active and not p.ready
print("PASS MPRIS bus controls and metadata")

# Queue an old EOS without running the main loop, then rapidly change selection.
# Only the final 1 kHz file should reach the filter. Inspect actual float PCM.
p.start(w.results, 0)
wait(lambda:p.position>.1)
p.bus.post(Gst.Message.new_eos(p.pipe))
p.skip(1)
p.skip(-1)
wait(lambda:p.position>.2)
assert p.index==0 and p.active
p.stop()
original_lookup = p.lookup
late = []
p.lookup = lambda key, cb: late.append(cb)
p.start(w.results, 0)
p.lookup = original_lookup
samples = []
def collect(pad, info):
    buf = info.get_buffer()
    data = buf.extract_dup(0, buf.get_size())
    samples.extend(memoryview(data).cast("f"))
    return Gst.PadProbeReturn.OK

pad = p.eq.get_static_pad("src")
probe = pad.add_probe(Gst.PadProbeType.BUFFER, collect)
p.skip(1)
late[0]((w.results[0]["id"], {}, "stale"))
wait(lambda:len(samples)>16000)
def measure():
    block = samples[-12000:]
    rms = math.sqrt(sum(x*x for x in block)/len(block))
    crossings = sum(x<0<=y for x,y in zip(block,block[1:]))
    return rms, crossings
flat, crossings = measure()
rate = pad.get_current_caps().get_structure(0).get_value("rate")
assert rate == 44100
assert abs(crossings-12000*1000/rate)<3 and .18 < flat < .21, (crossings,flat)
lib.state.update(enabled=True,eq=[0,0,0,-6,0,0])
p.equalize()
wait(lambda:p.ramp is None)
samples.clear()
wait(lambda:len(samples)>16000)
cut,_ = measure()
assert .46 < cut/flat < .54, (cut,flat)
lib.state.update(eq=[12]*6)
p.equalize()
wait(lambda:p.ramp is None)
assert p.headroom.get_property("volume")<.26
lib.state.update(enabled=False,eq=[0]*6)
p.equalize()
wait(lambda:p.ramp is None)
samples.clear()
wait(lambda:len(samples)>16000)
reset,_ = measure()
assert abs(reset/flat-1)<.01 and abs(p.pipe.get_property("volume")-.42)<.001
pad.remove_probe(probe)
p.stop()
print("PASS rapid skip, stale EOS and late lookup, 1 kHz RMS flat/cut/reset",flat,cut,reset)
w.show_page("settings")
assert w.normalize.get_active()
w.normalize.set_active(False)
assert Library().state["normalize"] is False
w.normalize.set_active(True)
assert Library().state["normalize"] is True and abs(p.pipe.get_property("volume")-.42)<.001
print("PASS volume leveling toggle and unchanged manual volume")
assert not w.saver.get_active()
w.saver.set_active(True)
assert Library().state["saver"]
w.saver.set_active(False)
assert not lib.state["discord_enabled"]
w.share.set_active(True)
sleep(.15)
assert not w.share.get_active() and not lib.state["discord_enabled"]
w.discord_id.set_text("123456789012345678")
click(w.body,"Zapisz ID")
assert Library().state["discord_id"]=="123456789012345678"
w.share.set_active(True)
assert Library().state["discord_enabled"]
w.share.set_active(False)
assert not Library().state["discord_enabled"]
w.look_scales["tint"].set_value(20)
w.look_scales["glass"].set_value(80)
assert not w.auto.get_active() and not lib.state["look"]["auto"] and w.stage.frost==.8
wait(lambda:Library().state["look"]["glass"]==80)
click(w.body,"Przywróć domyślny wygląd")
assert Library().state["look"]==lib.state["look"]==main.LOOK
click(w.stage.dock,"Pełny ekran")
assert w.stage.cinema and not w.stage.side.get_child_visible() and w.big_title.get_text()==w.title.get_text()
click(w.stage.dock,"Pełny ekran")
assert not w.stage.cinema and w.stage.side.get_child_visible()
print("PASS appearance sliders, reset and full screen player")
w.show_page("eq")
click(w.body,"Pełnia")
assert lib.state["eq"]==[3,2,0,-1,0,1]
print("PASS optional Discord setup, quality switch, fuller preset")
click(w.body,"Bas")
assert w.enabled.get_active() and lib.state["eq"]==[6,4,1,0,-1,0]
assert abs(p.headroom.get_property("volume")-10**(-6/20))<.001
width, height = w.eq_graph.get_width(),w.eq_graph.get_height()
assert width > 200 and height > 100
w.eq_drag.emit("drag-begin",width*3.5/6,10+15*(height-20)/24)
w.eq_drag.emit("drag-end",0.,0.)
assert lib.state["eq"][3]==-3
w.eq_keys.emit("key-pressed",main.Gdk.KEY_Down,0,main.Gdk.ModifierType(0))
assert w.eq_value.get_text()=="1 kHz · -4 dB"
assert p.eq.get_child_by_index(3).get_property("gain")==-4
w.enabled.set_active(False)
assert p.eq.get_child_by_index(3).get_property("gain")==0

click(w.body,"Zapisz preset")
enter("Trening")
assert lib.state["presets"]["Trening"][3]==-4
click(w.body,"Wyzeruj")
assert not any(lib.state["eq"])
assert not w.enabled.get_active()
click(w.body,"Trening")
assert p.eq.get_child_by_index(3).get_property("gain")==-4
assert w.enabled.get_active()
print("PASS mobile EQ, graph input, keyboard, reset, bypass and saved presets")
classic = lib.state["eq"].copy()
reference = [14.9,10.9,15.5,-14.3,1.5,2.5,-5.5,-1.1,3.2,7.6]
assert not lib.state["studio"]
p.start(w.results, 0)
wait(lambda:p.position>.15)
click(w.body,"Studio C")
wait(lambda:p.ramp is None)
assert p.active and p.studio_gains==reference
assert all(b.get_property("gain")==0 for b in p.bands)
assert abs(p.headroom.get_property("volume")-1)<.001
assert abs(p.pipe.get_property("volume")-.42)<.001
assert Library().state["studio"] and w.eq_value.get_text()=="Wzorzec C"
width, height = w.eq_graph.get_width(),w.eq_graph.get_height()
w.eq_drag.emit("drag-begin",width*.95,10+12*(height-20)/40)
w.eq_drag.emit("drag-end",0.,0.)
w.eq_keys.emit("key-pressed",main.Gdk.KEY_Up,0,main.Gdk.ModifierType(0))
wait(lambda:p.ramp is None)
assert p.studio_gains[-1]==9 and w.eq_value.get_text()=="16 kHz · +9 dB"
w.enabled.set_active(False)
wait(lambda:p.ramp is None)
assert not any(p.studio_gains) and not any(b.get_property("gain") for b in p.bands)
p.stop()
click(w.body,"Zapisz preset")
enter("Trening")
assert Library().state["studio_presets"]["Trening"][-1]==9
click(w.body,"Wyzeruj")
assert not any(lib.state["studio_eq"])
click(w.body,"Trening")
assert p.studio_gains[-1]==9 and w.enabled.get_active()
click(w.body,"Klasyczny")
assert lib.state["eq"]==classic and lib.state["presets"]["Trening"]==classic
assert not any(p.studio_gains)
click(w.body,"Studio C")
assert p.studio_gains[-1]==9
click(w.body,"Wzorzec C")
assert p.studio_gains==reference and Library().state["studio_eq"]==reference
click(w.body,"Klasyczny")
assert not Library().state["studio"] and lib.state["eq"]==classic
print("PASS Studio C live switching, bypass, tenth band, separate preset stores and reference")
w.show_page("lists")
click(w.tools,"Nowa playlista")
enter("A")
click(w.tools,"Zmień nazwę")
enter("B")
assert w.selected["name"]=="B"
w.add_menu(w.results[0])
sleep(.1)
click(dialog(),"B")
assert len(w.rows)==1
click(w.tools,"Usuń playlistę")
click(dialog(),"Usuń playlistę")
assert not lib.lists
print("PASS playlist dialogs")

pl = lib.create("Test")
lib.add(pl,w.results)
w.show_page("lists",pl)
w.shuffle.set_active(True)
assert pl["shuffle"]
click(w.body,"Odtwórz")
wait(lambda:p.position>.15)
assert any(row.has_css_class("current") for row,_ in w.rows)
assert len(p.queue)==2 and p.queue is not pl["songs"]
p.stop()
w.move(pl,0,1)
assert pl["songs"][0]["title"]=="beta"
w.move(pl,1,0)
w.add_now(pl)
w.show_page("stats")
assert "min" in w.minutes.get_text()
p.stop()
lib.commit()
assert Library().lists == lib.lists and Library().stats
print("PASS playlists and stats")
for ext in ["mp3","flac","ogg","m4a"]:
    track = main.local_song(Path(__file__).parent/("check."+ext))
    assert track["title"]=="Lunora-"+ext, track
    p.start([track])
    wait(lambda:p.position>.3)
    p.stop()
    print("PASS local tags and playback",ext)
w.show_page("search")
w.query.set_text("SoundHelix")
w.query.emit("activate")
wait(lambda: len(w.results)>2,55)
songs = w.results
print("PASS live search",len(songs))
for song in songs[:3]:
    p.start([song])
    wait(lambda: p.position>2 or not p.active,55)
    if p.position>2:
        break
assert p.position>2, w.status.get_text()
assert p.format.startswith("SoundCloud")
print("Selected stream",p.format)
print("PASS live audio",p.position,next(l for l in Path("/proc/self/status").read_text().splitlines() if l.startswith("VmRSS:")))
images = [s["image"] for s in songs if s["image"]]
if not images:
    images = [s["image"] for s in catalog.search("Monstercat") if s["image"]]
print("Art candidates",len(images))
for url in images:
    try:
        image = catalog.cover(url)
        if image and image.stat().st_size > 100:
            assert main.GdkPixbuf.Pixbuf.new_from_file(str(image)).get_width()>0
            break
    except OSError:
        continue
else:
    raise AssertionError("No decodable cover")
print("PASS artwork")
p.stop()
lib.add(pl,songs[:1])
w.show_page("home", refresh=True)
wait(lambda: len(w.rows)>0,70)
assert not any(s["id"]==songs[0]["id"] for _,s in w.rows)
print("PASS live recommendations",len(w.rows))
name,rows = catalog.playlist("37i9dQZF1DXcBWIGoYBM5M")
assert rows
print("PASS live Spotify",len(rows))

assert catalog.search("spotify:track:"+rows[0]["key"])
print("PASS live Spotify track search")
old_playlist, old_search = catalog.playlist, catalog.search
row = dict(artist="Test",title="Alpha",key="a"*22)
missing = dict(artist="Test",title="Beta",key="b"*22)
catalog.playlist = lambda _: ("Import",[row,missing])
catalog.search = lambda text: [dict(songs[0], artist="Test",title="Alpha")]
url = "https://open.spotify.com/playlist/"+"0"*22
w.import_link(url)
wait(lambda:w.selected and w.selected["name"]=="Import" and not w.importing)
imported=w.selected
assert len(imported["songs"])==1 and imported["missing"]==[missing]
w.import_link(url)
w.cancel_import()
sleep(.2)
assert imported["missing"]==[missing]
catalog.search = lambda text: [dict(songs[1],artist="Test",title="Beta")]
w.import_link(url)
wait(lambda:not w.importing)
assert len(imported["songs"])==2 and not imported["missing"]
assert not catalog.match(row,[dict(songs[0],artist="Test",title="Alpha (cover)")])
catalog.playlist, catalog.search = old_playlist, old_search
print("PASS match filtering, partial import, cancellation and retry")
youtube = "https://music.youtube.com/playlist?list=PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj"
apple = "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb"
soundcloud = "https://soundcloud.com/the-concept-band/sets/the-royal-concept-ep"
link, confirm, detected = w.import_dialog()
for bad in ("", "https://soundcloud.com/artist/track", "https://music.apple.com.fake.net/us/playlist/a/pl.123456",
            "https://music.youtube.com@bad.invalid/playlist?list=PL123456789"):
    link.set_text(bad)
    assert not confirm.get_sensitive()
for url, provider in [(apple,"Apple Music"),(youtube,"YouTube Music"),(soundcloud,"SoundCloud"),
                      ("https://open.spotify.com/playlist/"+"0"*22,"Spotify")]:
    link.set_text(url)
    assert confirm.get_sensitive() and detected.get_text()==provider
assert catalog.playlist_id("https://on.soundcloud.com/123ABC?x=3")=="short:/123ABC"
assert catalog.playlist_id(youtube.replace("/playlist?", "/watch?v=123&"))==catalog.playlist_id(youtube)
assert catalog.playlist_id(soundcloud+"/?si=x")==catalog.playlist_id(soundcloud)
assert catalog.identity(catalog.playlist_id(apple.replace("todays-hits","top")))==catalog.identity(catalog.playlist_id(apple))
print("PASS import dialog and provider recognition")
link.set_text(soundcloud)
confirm.emit("clicked")
wait(lambda:not w.importing,90)
direct=w.selected
assert direct and direct["source"]==catalog.playlist_id(soundcloud), w.status.get_text()
assert len(direct["songs"])>1 and direct["songs"][0]["id"]=="75206121",direct["missing"]
saved=Library().lists[-1]
assert [s["id"] for s in saved["songs"]]==[s["id"] for s in direct["songs"]]
count=len(lib.lists)
w.import_link(soundcloud+"?si=tag")
wait(lambda:not w.importing,60)
assert len(lib.lists)==count and w.selected is direct
print("PASS live SoundCloud set, original IDs, saved order and repeat import", len(direct["songs"]))
for url in (apple,youtube):
    key=catalog.playlist_id(url)
    name, rows=catalog.playlist(key)
    assert name and rows and rows[0]["artist"] and all(catalog.original(r["key"]) for r in rows)
    print("PASS live playlist",catalog.provider(key),len(rows))
    # Keep the real header and credits, but use a fixed catalogue for repeatable UI assertions.
    catalog.playlist=lambda _: (name,rows[:2])
    sample=rows[0]
    catalog.search=lambda _: [dict(songs[0],artist=sample["artist"],title=sample["title"])]
    w.import_link(url)
    wait(lambda:not w.importing)
    assert w.selected["source"]==key and w.selected["songs"]
    assert Library().lists[-1]["songs"][0]["id"]==songs[0]["id"]
    catalog.playlist, catalog.search = old_playlist, old_search
print("PASS Apple and YouTube Music import to library")
def slow_read(_):
    time.sleep(.2)
    return "Cancelled",[row]
catalog.playlist=slow_read
count=len(lib.lists)
w.import_link(youtube+"AA")
w.cancel_import()
sleep(.4)
assert len(lib.lists)==count
catalog.playlist=old_playlist
print("PASS late playlist metadata discarded after cancellation")
# The first track might become available after the second one was added.
catalog.playlist=lambda _: ("Retry order",[dict(artist="Test",title="Alpha",key="x"*22),
                                           dict(artist="Test",title="Beta",key="y"*22)])
catalog.search=lambda _: [dict(songs[1],artist="Test",title="Beta")]
retry_url="https://open.spotify.com/playlist/"+"9"*22
w.import_link(retry_url)
wait(lambda:not w.importing)
assert w.selected["songs"][0]["title"]=="Beta"
catalog.search=lambda _: [dict(songs[0],artist="Test",title="Alpha")]
w.import_link(retry_url)
wait(lambda:not w.importing)
assert [s["title"] for s in Library().lists[-1]["songs"]]==["Alpha","Beta"]
catalog.playlist, catalog.search = old_playlist, old_search
print("PASS restored missing song at its original position")
w.close()
assert not errors
print("PASS complete")
