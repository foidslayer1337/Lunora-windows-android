import sys
import time
from pathlib import Path
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, Gdk, GLib, Gio, Pango, GdkPixbuf

import catalog
from glass import Artwork, Stage, TrackList, backdrop, field, shade
from library import LOOK, Library, PRESETS, STUDIO_PRESETS, clock
from player import Player, background, local_song
from mpris import Mpris
from presence import Presence, valid_id

APP = "io.github.foidslayer1337.Lunora"
ROOT = Path(__file__).parent
VERT = Gtk.Orientation.VERTICAL


def box(*children, vertical=False, gap=10, style=None):
    item = Gtk.Box(orientation=VERT if vertical else Gtk.Orientation.HORIZONTAL, spacing=gap)
    if style:
        item.add_css_class(style)
    for child in children:
        item.append(child)
    return item


def label(text="", style=None, expand=False):
    item = Gtk.Label(label=text, xalign=0, hexpand=expand, ellipsize=Pango.EllipsizeMode.END)
    if style:
        item.add_css_class(style)
    return item


def button(text, fn, icon=None, style=None):
    item = Gtk.Button(valign=Gtk.Align.CENTER, tooltip_text=text)
    if icon:
        item.set_icon_name(icon+"-symbolic")
    else:
        item.set_label(text)
    if style:
        item.add_css_class(style)
    item.connect("clicked", lambda b: fn())
    return item


def length(seconds):
    minutes = int(seconds)//60
    return f"{minutes//60} h {minutes%60} min" if minutes >= 60 else f"{minutes} min"


def slider(value, low=0, high=100, vertical=False):
    item = Gtk.Scale.new_with_range(VERT if vertical else Gtk.Orientation.HORIZONTAL, low, high, 1)
    item.set_inverted(vertical)
    item.set_value(value)
    item.set_draw_value(False)
    return item


def clear(parent):
    while parent.get_first_child():
        parent.remove(parent.get_first_child())


class Window(Gtk.ApplicationWindow):
    def __init__(self, app, lib):
        super().__init__(application=app, title="Lunora", default_width=1120, default_height=740)
        self.lib = lib
        self.discord = Presence()
        self.player = Player(lib, self.changed, self.notice)
        self.page = self.selected = self.importing = self.timer = self.hush = self.list = self.still = None
        # Differs from "no song" so the first refresh also draws the empty player.
        self.current_art = self.tint = False
        self.request_id = self.look_save = 0
        self.results = []
        self.nav = {}
        self.art = Artwork(APP, lambda url, size: Path(url) if url.startswith("/") else catalog.cover(url, size),
                           background)
        logo = Gtk.Image.new_from_icon_name(APP)
        logo.set_pixel_size(32)
        brand = box(Gtk.WindowControls(side=Gtk.PackType.START), logo, label("Lunora", "logo"), style="brand")
        side = box(Gtk.WindowHandle(child=brand), vertical=True, style="side", gap=4)
        side.set_hexpand(False)
        for key, name, icon in [("home","Dla Ciebie","go-home"), ("search","Szukaj","system-search"),
                                ("lists","Playlisty","view-list"), ("eq","Korektor","audio-volume-high"),
                                ("stats","Statystyki","starred"), ("settings","Ustawienia","emblem-system")]:
            control = button(name, lambda key=key: self.show_page(key), style="nav")
            control.set_child(box(Gtk.Image.new_from_icon_name(icon+"-symbolic"), label(name, expand=True), gap=13))
            control.set_valign(Gtk.Align.FILL)
            self.nav[key] = control
            side.append(control)
        spacer = box()
        spacer.set_vexpand(True)
        side.append(spacer)
        files = button("Otwórz pliki", self.files, style="nav")
        files.set_child(box(Gtk.Image.new_from_icon_name("document-open-symbolic"), label("Otwórz pliki", expand=True), gap=13))
        side.append(files)
        self.heading = label("", "title", True)
        self.tools = box(gap=8)
        self.body = box(vertical=True, gap=6, style="body")
        self.scroll = Gtk.ScrolledWindow(vexpand=True, hexpand=True, child=self.body)
        self.scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.status = label("", "message")
        self.cancel = button("Zatrzymaj import", self.cancel_import, style="quiet")
        self.cancel.set_visible(False)
        self.toast = box(self.status, self.cancel, style="toast")
        self.toast.set_visible(False)
        head = Gtk.WindowHandle(child=box(self.heading, self.tools, Gtk.WindowControls(side=Gtk.PackType.END), style="head"))
        content = box(head, self.scroll, vertical=True, gap=0)
        # The page runs behind the title bar area, so the glass reaches every edge.
        bar = Gtk.Box()
        bar.set_visible(False)
        self.set_titlebar(bar)
        self.lights = field()
        self.stage = Stage(content, side, self.transport(), self.toast, self.poster())
        self.set_child(self.stage)
        self.accents = Gtk.CssProvider()
        Gtk.StyleContext.add_provider_for_display(self.get_display(), self.accents, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION+1)
        self.dress()
        keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        keys.connect("key-pressed", self.shortcut)
        self.add_controller(keys)
        pointer = Gtk.EventControllerMotion()
        pointer.connect("motion", self.pointer_moved)
        self.add_controller(pointer)
        self.pointer = None
        self.connect("notify::fullscreened", lambda *_: self.is_fullscreen() or self.cinema(False))
        self.connect("close-request", self.close_player)
        try:
            self.remote = Mpris(self, self.player)
        except GLib.Error:
            self.remote = None
        self.changed()
        self.show_page("home")
        self.last_stats = 0
        if lib.notice:
            self.notice(lib.notice)

    @property
    def rows(self):
        return self.list.visible() if self.list else []

    def close_player(self, *_):
        self.discord.close()
        self.importing = None
        self.request_id += 1
        self.player.stop()
        self.lib.commit()
        for source in (self.timer, self.hush, self.still, self.look_save):
            if source:
                GLib.source_remove(source)
        self.timer = self.hush = self.still = None
        self.look_save = 0
        if self.remote:
            Gio.bus_unown_name(self.remote.owner)
            for reg in self.remote.registrations:
                self.remote.bus.unregister_object(reg)
        return False

    def transport(self):
        p = self.player
        self.cover = Gtk.Image(css_classes=["art"], overflow=Gtk.Overflow.HIDDEN)
        self.title = label("Wybierz utwór", "bold")
        self.artist = label("", "muted")
        self.toggle = button("Odtwórz lub wstrzymaj", p.toggle, "media-playback-start", "play")
        self.prev = button("Poprzedni", lambda: p.skip(-1), "media-skip-backward")
        self.next = button("Następny", lambda: p.skip(1), "media-skip-forward")
        controls = box(self.prev, self.toggle, self.next, gap=4)
        self.pos, self.end = label("0:00", "time"), label("0:00", "time")
        self.progress = slider(0, 0, 1000)
        self.progress.set_hexpand(True)
        self.progress.connect("change-value", self.seek)
        self.volume = slider(self.lib.state["volume"]*100)
        self.volume.set_size_request(96, -1)
        self.volume.connect("value-changed", self.volume_changed)
        self.unmuted = .75
        self.mute = button("Wycisz", self.mute_clicked, "audio-volume-high")
        self.artist.set_hexpand(True)
        middle = box(box(self.title, self.artist, gap=9), box(self.pos, self.progress, self.end, gap=9),
                     vertical=True, gap=0)
        middle.set_valign(Gtk.Align.CENTER)
        return box(controls, self.cover, middle, button("Dodaj do playlisty", lambda: self.add_menu(p.song), "list-add"),
                   self.mute, self.volume, button("Pełny ekran", self.toggle_cinema, "view-fullscreen"),
                   style="transport", gap=10)

    def poster(self):
        self.big_cover = Gtk.Image(css_classes=["art"], overflow=Gtk.Overflow.HIDDEN, halign=Gtk.Align.CENTER)
        self.big_title, self.big_artist = label("", "title"), label("", "muted")
        text = box(self.big_title, self.big_artist, vertical=True, gap=4)
        for item in (self.big_title, self.big_artist):
            item.set_xalign(.5)
            item.set_max_width_chars(48)
        layout = box(self.big_cover, text, vertical=True, gap=26, style="poster")
        layout.set_valign(Gtk.Align.CENTER)
        return layout

    def shortcut(self, _, key, code, state):
        typing = isinstance(self.get_focus(), Gtk.Text)
        if key == Gdk.KEY_F11:
            self.unfullscreen() if self.is_fullscreen() else self.fullscreen()
        elif key == Gdk.KEY_Escape and self.is_fullscreen():
            self.unfullscreen()
        elif key in (Gdk.KEY_f, Gdk.KEY_F) and not typing and not state & Gdk.ModifierType.CONTROL_MASK:
            self.toggle_cinema()
        else:
            return False
        return True

    def toggle_cinema(self):
        if self.stage.cinema:
            self.unfullscreen()
            self.cinema(False)
        else:
            self.cinema(True)
            self.fullscreen()

    def cinema(self, on):
        """Swap the page for a large cover with the dock, or bring the page back."""
        if self.stage.cinema == on:
            return
        self.stage.set_cinema(on)
        self.show_poster()
        self.pointer = None
        self.rest(on)

    def show_poster(self):
        song = self.player.song if self.stage.cinema else None
        height = self.get_height()
        monitor = self.get_surface() and self.get_display().get_monitor_at_surface(self.get_surface())
        if monitor:
            height = max(height, monitor.get_geometry().height)
        # An empty player shows the app icon. Outside this mode the large cover leaves memory.
        size = max(220, min(560, int(height*.52)))
        self.art.show(self.big_cover, song and song.get("image"), size)
        self.big_title.set_text(song["title"] if song else "Wybierz utwór")
        self.big_artist.set_text(song["artist"] if song else "")

    def pointer_moved(self, _, x, y):
        # GTK repeats the last position after a redraw, so only a real move counts.
        if self.stage.cinema and (x, y) != self.pointer:
            self.pointer = x, y
            self.rest(True)

    def rest(self, start):
        """Show the dock now and hide it with the pointer after three quiet seconds."""
        self.stage.set_quiet(False)
        self.set_cursor(None)
        if self.still:
            GLib.source_remove(self.still)
            self.still = None

        def hide():
            self.still = None
            if self.player.active:
                self.stage.set_quiet(True)
                self.set_cursor_from_name("none")
            return False
        if start:
            self.still = GLib.timeout_add_seconds(3, hide)

    def mute_clicked(self):
        current = self.lib.state["volume"]
        if current:
            self.unmuted = current
        self.volume.set_value(0 if current else self.unmuted*100)

    def volume_changed(self, scale):
        self.player.volume(scale.get_value()/100)
        self.changed()

    def seek(self, scale, scroll, value):
        self.player.seek(self.player.duration*value/1000)
        return True

    def changed(self):
        p = self.player
        for control in (self.prev, self.toggle, self.next):
            control.set_sensitive(bool(p.song))
        self.progress.set_sensitive(bool(p.ready and p.duration))
        self.toggle.set_icon_name("media-playback-"+("pause" if p.active else "start")+"-symbolic")
        self.mute.set_icon_name("audio-volume-"+("high" if self.lib.state["volume"] else "muted")+"-symbolic")
        if p.song is not self.current_art:
            self.current_art = p.song
            self.art.show(self.cover, p.song and p.song.get("image"), 46)
            self.title.set_text(p.song["title"] if p.song else "Wybierz utwór")
            self.artist.set_text(p.song["artist"] if p.song else "")
            self.relight(p.song and p.song.get("image"))
            if self.stage.cinema:
                self.show_poster()
        if self.list:
            self.list.highlight()
        self.pos.set_text(clock(p.position))
        self.end.set_text(clock(p.duration))
        self.paint_progress()
        self.sync_presence()
        if self.remote:
            self.remote.notify()
        # An idle player has nothing to poll, so let the process sleep.
        if p.active and not self.timer:
            self.timer = GLib.timeout_add(350, self.tick)
        elif not p.active and self.timer:
            GLib.source_remove(self.timer)
            self.timer = None

    def relight(self, url):
        """Let the current cover light the room behind the glass."""
        if url == self.tint:
            return
        self.tint = url

        def done(lights):
            if self.tint == url and isinstance(lights, list):
                self.lights = lights
                self.dress()
        background(lambda: field(url and self.art.fetch(url, 46)), done, done)

    def dress(self):
        """Apply the colour and glass settings."""
        look = self.lib.state["look"]
        self.accent = shade(look["accent"], 1, .87)
        self.accents.load_from_data("@define-color mint #%02x%02x%02x;" % tuple(round(255*c) for c in self.accent), -1)
        lights = self.lights if look["auto"] else field(hue=look["tint"])
        self.stage.frost = look["glass"]/100
        self.stage.paint(backdrop(lights, look["colour"], look["light"]))

    def playing(self, song):
        return bool(self.player.song and self.player.song["id"] == song["id"])

    def paint_progress(self):
        p = self.player
        value = 1000*p.position/p.duration if p.duration else 0
        # Skip redraws that would move the handle by less than half a pixel.
        if not value or abs(value-self.progress.get_value())*self.progress.get_width() >= 500:
            self.progress.set_value(value)

    def tick(self):
        p = self.player
        p.tick()
        self.sync_presence()
        self.pos.set_text(clock(p.position))
        self.paint_progress()
        if self.page == "stats" and time.monotonic()-self.last_stats >= 1:
            self.last_stats = time.monotonic()
            self.update_stats()
        return True

    def notice(self, message):
        self.status.set_text(message)
        self.status.set_tooltip_text(message)
        self.toast.set_visible(bool(message) or self.cancel.get_visible())
        if self.hush:
            GLib.source_remove(self.hush)
            self.hush = None
        # Progress messages end with "…" or belong to an import. The rest fade on their own.
        if message and not message.endswith("…") and not self.importing:
            self.hush = GLib.timeout_add_seconds(9, self.dismiss)

    def dismiss(self):
        self.hush = None
        self.toast.set_visible(False)
        return False

    def error(self, exc):
        self.notice(str(exc) if isinstance(exc, (ValueError, OSError)) else "Nie udało się pobrać danych. Spróbuj ponownie.")

    def picture(self, song, size):
        image = Gtk.Image(css_classes=["art"], overflow=Gtk.Overflow.HIDDEN)
        self.art.show(image, song and song.get("image"), size)
        return image

    def show_page(self, page, playlist=None, refresh=False):
        self.page, self.selected = page, playlist
        self.request_id += 1
        self.drop_list()
        clear(self.body)
        clear(self.tools)
        self.scroll.get_vadjustment().set_value(0)
        for key, item in self.nav.items():
            (item.add_css_class if key == page else item.remove_css_class)("active")
        if not self.importing:
            self.notice("")
        if page == "home":
            self.heading.set_text("Dla Ciebie")
            self.tools.append(button("Odśwież", lambda: self.show_page("home", refresh=True), "view-refresh"))
            songs = [s for pl in self.lib.lists for s in pl["songs"]]
            if self.lib.lists:
                self.shelf(self.lib.lists[:6])
            if any(s["id"].isdigit() for s in songs):
                self.body.append(label("Podobne do Twoich playlist", "headline"))
                feed = box(vertical=True, gap=5)
                self.body.append(feed)
                self.fetch(lambda: catalog.discover(songs, refresh), lambda items: self.tracks(items, parent=feed))
            else:
                find = button("Znajdź muzykę", lambda: self.show_page("search"), style="primary")
                find.set_halign(Gtk.Align.START)
                self.body.append(box(label("Twój pierwszy miks", "headline"),
                                     label("Dodaj utwory z SoundCloud do playlist, żeby odkryć podobną muzykę.", "muted"),
                                     find, style="hero", vertical=True, gap=14))
        elif page == "search":
            self.heading.set_text("Szukaj")
            self.query = Gtk.Entry(placeholder_text="Tytuł, wykonawca lub link do playlisty", hexpand=True,
                                   primary_icon_name="system-search-symbolic", css_classes=["search"])
            self.query.connect("activate", lambda _: self.search())
            self.body.append(box(self.query, button("Szukaj", self.search, style="primary")))
            self.result_box = box(vertical=True, gap=5)
            self.body.append(self.result_box)
            self.query.grab_focus()
            self.tracks(self.results, parent=self.result_box, empty=False)
        elif page == "lists":
            self.library(playlist)
        elif page == "eq":
            self.equalizer()
        elif page == "settings":
            self.heading.set_text("Ustawienia")
            self.appearance()
            self.playback_settings()
        elif page == "stats":
            self.heading.set_text("Statystyki")
            self.minutes = label("", "figure")
            self.favorite = label("", "headline")
            self.body.append(box(label("Czas słuchania", "muted"), self.minutes,
                                 label("Najdłużej słuchany utwór", "muted"), self.favorite, vertical=True,
                                 style="hero", gap=4))
            self.top = box(vertical=True, gap=6)
            self.body.append(self.top)
            self.last_ranking = None
            self.update_stats()

    def update_stats(self):
        ranking = self.lib.ranking()
        total = int(sum(e["seconds"] for e in ranking))
        self.minutes.set_text(f"{total//60} min {total%60:02} s")
        self.favorite.set_text("   ·   ".join([ranking[0]["song"]["title"], ranking[0]["song"]["artist"]])
                               if ranking else "Zacznij słuchać")
        leaders = [(e["song"]["id"], int(e["seconds"])) for e in ranking[:5]]
        if self.last_ranking != leaders:
            self.last_ranking = leaders
            clear(self.top)
            for e in ranking[:5]:
                s = e["song"]
                self.top.append(box(self.picture(s, 40), label(s["title"]+"  ·  "+s["artist"], "bold", True),
                                    label(clock(e["seconds"]), "time"),
                                    button("Odtwórz", lambda s=s: self.player.start([s]), "media-playback-start"),
                                    style="leader", gap=13))

    def fetch(self, work, done):
        self.request_id += 1
        serial = self.request_id
        self.notice("Szukam…")

        def complete(result):
            if serial == self.request_id:
                self.notice("")
                if isinstance(result, Exception):
                    self.error(result)
                else:
                    done(result)
        background(work, complete, complete)

    def search(self):
        text = self.query.get_text().strip()
        if not text:
            return
        if catalog.playlist_id(text):
            self.import_link(text)
            return

        def display(songs):
            self.drop_list()
            clear(self.result_box)
            self.results = songs
            self.tracks(songs, parent=self.result_box)
        self.fetch(lambda: catalog.search(text), display)

    def drop_list(self):
        if self.list:
            self.list.close()
            self.list = None

    def tracks(self, songs, playlist=None, parent=None, empty=True):
        parent = parent or self.body
        if not songs:
            if empty:
                parent.append(label("Brak utworów", "muted"))
            return
        self.drop_list()
        self.list = TrackList(songs, self.scroll, self.art, label, clock,
                              lambda i: self.player.start(songs, i, bool(playlist and playlist["shuffle"])),
                              lambda i, anchor: self.song_menu(songs, i, playlist, anchor), self.playing)
        parent.append(self.list)

    def song_menu(self, songs, i, playlist, anchor):
        menu = Gtk.Popover(has_arrow=False, halign=Gtk.Align.END)
        items = box(vertical=True, gap=2)

        def item(text, icon, action, enabled=True):
            def run():
                menu.popdown()
                action()
            control = button(text, run, style="nav")
            control.set_child(box(Gtk.Image.new_from_icon_name(icon+"-symbolic"), label(text, expand=True)))
            control.set_sensitive(enabled)
            items.append(control)
        item("Dodaj do playlisty", "list-add", lambda: self.add_menu(songs[i]))
        if playlist:
            item("W górę", "go-up", lambda: self.move(playlist, i, -1), i > 0)
            item("W dół", "go-down", lambda: self.move(playlist, i, 1), i+1 < len(songs))
            item("Usuń z playlisty", "list-remove", lambda: self.move(playlist, i, 0))
        menu.set_child(items)
        menu.set_parent(anchor)
        # Unparent after the click handler of the chosen item has returned.
        menu.connect("closed", lambda m: GLib.idle_add(lambda: m.get_parent() and m.unparent() or False))
        menu.popup()

    def move(self, pl, i, step):
        songs = pl["songs"]
        song = songs.pop(i)
        if step:
            songs.insert(i+step, song)
        self.lib.commit()
        if self.list and self.list.songs is songs and songs:
            self.list.refresh()
        else:
            self.show_page("lists", pl)

    def dialog(self, title):
        dialog = Gtk.Window(transient_for=self, modal=True, title=title, default_width=390, destroy_with_parent=True)
        layout = box(label(title, "headline"), vertical=True, style="sheet", gap=12)
        dialog.add_css_class("dialog")
        dialog.set_child(layout)
        return dialog, layout

    def prompt(self, title, action, initial=""):
        dialog, layout = self.dialog(title)
        entry = Gtk.Entry(text=initial, max_length=300)
        layout.append(entry)

        def finish():
            name = entry.get_text().strip()
            if name:
                dialog.close()
                action(name)
        entry.connect("activate", lambda _: finish())
        layout.append(button("Zatwierdź", finish, style="primary"))
        dialog.present()
        entry.grab_focus()

    def add_menu(self, song):
        if not song:
            self.notice("Najpierw wybierz utwór.")
            return
        dialog, layout = self.dialog("Dodaj do playlisty")

        def choose(pl):
            dialog.close()
            self.lib.add(pl, [song])
            if self.page == "lists":
                self.show_page("lists", self.selected)
            self.notice("Zapisano w playliście „"+pl["name"]+"”")

        def create():
            dialog.close()
            self.prompt("Nowa playlista", lambda name: choose(self.lib.create(name)))
        layout.append(button("Nowa playlista", create, style="primary"))
        choices = box(vertical=True)
        for pl in self.lib.lists:
            choices.append(button(pl["name"], lambda pl=pl: choose(pl)))
        if self.lib.lists:
            layout.append(Gtk.ScrolledWindow(child=choices, min_content_height=220))
        dialog.present()

    def shelf(self, items):
        grid = Gtk.FlowBox(selection_mode=Gtk.SelectionMode.NONE, homogeneous=True, column_spacing=4, row_spacing=4,
                           min_children_per_line=3, max_children_per_line=8, css_classes=["shelf"])
        for item in items:
            songs = item["songs"]
            control = button(item["name"], lambda item=item: self.show_page("lists", item), style="card")
            desc = f"{len(songs)} utw.  ·  {length(sum(s['duration'] for s in songs))}"
            name, note = label(item["name"], "bold"), label(desc, "muted")
            for text in (name, note):
                text.set_max_width_chars(14)
            cover = self.picture(next((s for s in songs if s.get("image")), None), 132)
            cover.set_halign(Gtk.Align.START)
            card = box(cover, name, note, vertical=True, gap=2)
            if item.get("source"):
                control.set_tooltip_text(item["name"]+" · "+catalog.provider(item["source"]))
            control.set_child(card)
            grid.append(control)
        self.body.append(grid)

    def library(self, pl):
        if not pl:
            self.heading.set_text("Playlisty")
            self.tools.append(button("Importuj playlistę", self.import_dialog))
            self.tools.append(button("Nowa playlista", lambda: self.prompt("Nowa playlista",
                                     lambda name: self.show_page("lists",self.lib.create(name))), style="primary"))
            if self.lib.lists:
                self.shelf(self.lib.lists)
            else:
                self.body.append(label("Utwórz playlistę lub zaimportuj publiczną listę z innego serwisu.", "muted"))
            return
        self.heading.set_text(pl["name"])

        def rename(name):
            pl["name"] = name
            self.lib.commit()
            self.heading.set_text(name)

        def shuffle(switch, _):
            pl["shuffle"] = switch.get_active()
            self.lib.commit()

        def delete():
            dialog, layout = self.dialog("Usunąć playlistę?")
            def confirm():
                dialog.close()
                if self.importing is pl:
                    self.cancel_import()
                self.lib.lists.remove(pl)
                self.lib.commit()
                self.show_page("lists")
            layout.append(label(pl["name"]))
            layout.append(button("Usuń playlistę", confirm))
            dialog.present()

        def play():
            songs = pl["songs"]
            if songs:
                import random
                index = random.randrange(len(songs)) if pl["shuffle"] else 0
                self.player.start(songs, index, pl["shuffle"])

        self.tools.append(button("Playlisty", lambda: self.show_page("lists"), "go-previous"))
        self.tools.append(button("Zmień nazwę", lambda: self.prompt("Nazwa playlisty", rename, pl["name"]), "document-edit"))
        self.tools.append(button("Usuń playlistę", delete, "user-trash"))
        self.shuffle = Gtk.Switch(active=pl["shuffle"], valign=Gtk.Align.CENTER)
        self.shuffle.connect("notify::active", shuffle)
        self.body.append(box(button("Odtwórz", play, style="primary"), label("Losowo"), self.shuffle,
                             button("Dodaj pliki", self.files), button("Dodaj grany utwór", lambda: self.add_now(pl))))
        self.tracks(pl["songs"], pl)
        if pl["missing"] and self.importing is not pl:
            self.body.append(button(f"Ponów dopasowanie ({len(pl['missing'])})", lambda: self.resume(pl)))
            for row in pl["missing"][:60]:
                url = catalog.original(row["key"])
                if not url:
                    continue
                link = Gtk.LinkButton.new_with_label(url, catalog.provider(row["key"])+" ↗")
                self.body.append(box(label(row["title"]+" · "+row["artist"],"muted",True),link))

    def add_now(self, pl):
        if self.player.song:
            self.lib.add(pl, [self.player.song])
            self.show_page("lists", pl)
        else:
            self.notice("Najpierw włącz utwór.")

    def import_dialog(self):
        if self.importing:
            self.notice("Import już trwa.")
            return
        dialog, layout = self.dialog("Importuj playlistę")
        dialog.set_default_size(546, -1)
        layout.append(label("Wklej link do publicznej playlisty. Lunora rozpozna serwis.", "muted"))
        chips = box(gap=6)
        for name, color in [("Spotify","#68E098"), ("Apple Music","#FF8095"), ("YouTube Music","#FF685D"), ("SoundCloud","#FFAB63")]:
            dot = label()
            dot.set_markup('<span foreground="'+color+'">●</span>')
            chips.append(box(dot,label(name),gap=5,style="provider"))
        layout.append(chips)
        link = Gtk.Entry(placeholder_text="https://…", max_length=2048)
        detected = label("", "accent")
        detail = Gtk.Label(wrap=True, xalign=0, max_width_chars=58, css_classes=["muted"])
        for item in (link,detected,detail):
            layout.append(item)

        def finish():
            if catalog.playlist_id(link.get_text()):
                dialog.close()
                self.import_link(link.get_text())

        confirm = button("Importuj", finish, style="primary")
        actions = box(button("Anuluj",dialog.close),confirm)
        actions.set_halign(Gtk.Align.END)
        layout.append(actions)

        def detect(*_):
            key = catalog.playlist_id(link.get_text())
            confirm.set_sensitive(bool(key))
            detected.set_text(catalog.provider(key) if key else
                              "Nie rozpoznano linku. Skopiuj link do całej playlisty." if link.get_text().strip() else "Link do playlisty")
            detail.set_text("Dodamy dostępne nagrania z tej listy z zachowaniem ich kolejności."
                            if catalog.provider(key)=="SoundCloud" else
                            "Lunora wyszuka odpowiedniki na SoundCloud. Publiczny podgląd może być niepełny. Brakujące utwory możesz dopasować ponownie.")
        detect()
        link.connect("changed",detect)
        link.connect("activate",lambda _:finish())
        dialog.present()
        link.grab_focus()
        return link, confirm, detected

    def import_link(self, text):
        key = catalog.playlist_id(text)
        if not key or self.importing:
            self.notice("Sprawdź link lub zakończ poprzedni import.")
            return
        existing = next((p for p in self.lib.lists if catalog.identity(p["source"]) == catalog.identity(key)), None)
        if existing:
            self.resume(existing)
            return
        token = self.importing = object()
        self.cancel.set_visible(True)
        self.notice(catalog.provider(key)+"  ·  Odczytuję publiczną playlistę…")

        def begin(result):
            if self.importing is not token:
                return
            self.importing = None
            self.cancel.set_visible(False)
            if isinstance(result,Exception):
                self.error(result)
                return
            name, rows = result
            pl = self.lib.create(name, key)
            for pos,row in enumerate(rows):
                row["position"] = pos
            pl["missing"] = rows
            self.lib.commit()
            self.resume(pl)
        background(lambda: catalog.playlist(key), begin, begin)

    def cancel_import(self):
        playlist = self.importing
        self.importing = None
        self.cancel.set_visible(False)
        if playlist and self.selected is playlist:
            self.show_page("lists", playlist)
        self.notice("Import zatrzymany. Wklej link ponownie, żeby wznowić.")

    def resume(self, pl):
        if self.importing:
            return
        self.importing = pl
        self.cancel.set_visible(True)
        pending = list(pl["missing"])
        total = len(pending)
        provider = catalog.provider(pl["source"])
        token = self.import_token = object()
        self.show_page("lists", pl)

        def advance():
            if self.importing is not pl or self.import_token is not token:
                return
            if not pending:
                self.importing = None
                self.cancel.set_visible(False)
                if self.selected is pl:
                    self.show_page("lists", pl)
                self.notice(f"{provider}  ·  Na liście {len(pl['songs'])}  ·  Do ponowienia {len(pl['missing'])}")
                return
            direct = provider=="SoundCloud"
            batch = pending[:16 if direct else 1]
            del pending[:len(batch)]
            self.notice(f"{provider}  ·  {total-len(pending)} / {total}  ·  {batch[0]['title']}")

            def lookup():
                if direct:
                    ids = [row["key"][3:] for row in batch]
                    exact = {song["id"]:song for song in catalog.metadata("tracks",",".join(ids))}
                    return [exact.get(track) for track in ids]
                row = batch[0]
                return [catalog.match(row,catalog.search(row["artist"]+" "+row["title"]))]

            def finish(results):
                if self.importing is not pl or self.import_token is not token:
                    return
                for row,song in zip(batch,results):
                    if song:
                        pl["missing"].remove(row)
                        order = row.get("position")
                        index = len(pl["songs"])
                        if order is not None:
                            index = next((i for i,old in enumerate(pl["songs"])
                                          if old.get("import_position") is not None and
                                          old["import_position"]>order),index)
                        pl["songs"].insert(index,dict(song,import_position=order))
                self.lib.commit()
                if any(results) and self.selected is pl:
                    if self.list:
                        self.list.refresh()
                    else:
                        self.show_page("lists", pl)
                advance()
            background(lookup,finish,lambda _:finish([]))
        advance()

    def files(self):
        chooser = Gtk.FileChooserNative.new("Otwórz pliki audio", self, Gtk.FileChooserAction.OPEN, "Otwórz", "Anuluj")
        chooser.set_select_multiple(True)
        audio = Gtk.FileFilter()
        audio.set_name("Muzyka")
        audio.add_mime_type("audio/*")
        chooser.add_filter(audio)
        pl = self.selected
        def respond(dialog, response):
            if response == Gtk.ResponseType.ACCEPT:
                self.open_files([file.get_path() for file in dialog.get_files()], pl)
            dialog.destroy()
        chooser.connect("response", respond)
        self.chooser = chooser
        chooser.show()

    def open_files(self, paths, pl=None):
        def read():
            songs = []
            for path in paths:
                try:
                    if path:
                        songs.append(local_song(path))
                except (ValueError, GLib.Error, OSError):
                    continue
            return songs

        def done(songs):
            if songs:
                if pl and pl in self.lib.lists:
                    self.lib.add(pl, songs)
                    self.show_page("lists", pl)
                else:
                    self.results = songs
                    self.show_page("search")
                    self.player.start(songs)
            if len(songs) < len(paths):
                self.notice(f"Pominięto {len(paths)-len(songs)} nieobsługiwanych plików.")
        self.notice("Czytam pliki…")
        background(read, done, self.error)

    def sync_presence(self):
        p, state = self.player, self.lib.state
        playing = p.ready and p.active and not p.buffering and p.position > 0
        self.discord.update(state["discord_id"] if state["discord_enabled"] else "",
                            p.song if playing else None, p.position, p.duration)
        if self.page == "settings" and hasattr(self, "discord_status"):
            if state["discord_enabled"]:
                self.discord_status.set_text(self.discord.status if playing else "Włącz odtwarzanie")
            self.stream_label.set_text(p.format or "Brak aktywnego strumienia")

    def appearance(self):
        look = self.lib.state["look"]
        self.look_scales, values = {}, {}
        self.auto = Gtk.Switch(active=look["auto"], valign=Gtk.Align.CENTER)

        def show():
            for key, value in values.items():
                value.set_text(f"{look[key]}°" if key in ("accent", "tint") else f"{look[key]}%")
            self.dress()

        def store():
            # Dragging fires many times a second, one write after it is enough.
            self.look_save = 0
            self.lib.commit()
            return False

        def changed(scale, key):
            value = round(scale.get_value())
            if look[key] == value:
                return
            look[key] = value
            if key == "tint" and look["auto"]:
                self.auto.set_active(False)
            show()
            if self.look_save:
                GLib.source_remove(self.look_save)
            self.look_save = GLib.timeout_add(400, store)

        def automatic(switch, _):
            look["auto"] = switch.get_active()
            show()
            self.lib.commit()

        def reset():
            look.update(LOOK)
            for key, scale in self.look_scales.items():
                scale.set_value(look[key])
            self.auto.set_active(True)
            show()
            self.lib.commit()

        panel = box(box(label("Wygląd", "headline", True), button("Przywróć domyślny wygląd", reset)),
                    box(label("Kolor tła z okładki", "bold", True), self.auto), vertical=True, style="graph")
        for key, name, high in [("accent","Akcent",360), ("tint","Odcień tła",360), ("colour","Nasycenie",100),
                                ("light","Jasność",100), ("glass","Szkło: przejrzyste – matowe",100)]:
            scale = self.look_scales[key] = slider(look[key], 0, high)
            scale.set_hexpand(True)
            scale.update_property([Gtk.AccessibleProperty.LABEL], [name])
            if high == 360:
                scale.add_css_class("hue")
            scale.connect("value-changed", changed, key)
            title = label(name)
            title.set_size_request(200, -1)
            values[key] = label("", "time")
            values[key].add_css_class("value")
            values[key].set_xalign(1)
            panel.append(box(title, scale, values[key]))
        self.auto.connect("notify::active", automatic)
        panel.append(label("F11: cały program na pełnym ekranie  ·  F: okładka na pełnym ekranie  ·  Esc: wyjście", "muted"))
        self.body.append(panel)
        show()

    def playback_settings(self):
        state = self.lib.state
        self.normalize = Gtk.Switch(active=state["normalize"], valign=Gtk.Align.CENTER)

        def level_changed(toggle, _):
            state["normalize"] = toggle.get_active()
            self.player.studio.set_property("normalize", state["normalize"])
            self.lib.commit()

        self.normalize.connect("notify::active", level_changed)
        self.saver = Gtk.Switch(active=state["saver"], valign=Gtk.Align.CENTER)
        quality = label("", "bold", True)
        self.stream_label = label(self.player.format or "Brak aktywnego strumienia", "accent")
        self.discord_id = Gtk.Entry(placeholder_text="Application ID", text=state["discord_id"],
                                    max_length=20, hexpand=True)
        self.share = Gtk.Switch(active=state["discord_enabled"], valign=Gtk.Align.CENTER)
        self.discord_status = label("Udostępnianie wyłączone", "accent")

        def quality_changed(*args):
            saving = self.saver.get_active()
            quality.set_text("Oszczędna · cel 96 kb/s" if saving else "Najwyższa dostępna jakość")
            if saving != state["saver"]:
                state["saver"] = saving
                self.player.warmed = False
                self.lib.commit()

        def apply(*args):
            value = self.discord_id.get_text().strip()
            if args and not self.share.get_active():
                state["discord_enabled"] = False
                self.discord_status.set_text("Udostępnianie wyłączone")
            elif not valid_id(value) and (value or args):
                self.share.set_active(state["discord_enabled"])
                self.discord_status.set_text("Wklej numeryczne Application ID (17–20 cyfr).")
                return
            else:
                state["discord_id"] = value
                state["discord_enabled"] = bool(value) and self.share.get_active()
                if not value:
                    self.share.set_active(False)
                self.discord_status.set_text("ID zapisane" if value else "Udostępnianie wyłączone")
            self.lib.commit()
            self.sync_presence()

        def hint(text):
            return Gtk.Label(label=text, xalign=0, wrap=True, max_width_chars=65, css_classes=["muted"])

        quality_changed()
        self.saver.connect("notify::active", quality_changed)
        self.share.connect("notify::active", apply)
        link = Gtk.LinkButton.new_with_label("https://discord.com/developers/applications","Portal Discord ↗")
        self.body.append(box(label("Odtwarzanie", "headline"),
            box(quality,label("Oszczędzaj dane"),self.saver),self.stream_label,
            hint("Zmiana jakości od następnego uruchomienia utworu."),
            box(label("Wyrównuj głośność","bold",True),self.normalize),
            hint("Dopasowuje poziom kolejnych utworów podczas odtwarzania. Pierwsze sekundy mogą się różnić."),
            box(label("Discord Rich Presence","bold",True), label("Udostępniaj"),self.share),
            hint("Pokaż tytuł, wykonawcę i czas odtwarzania na swoim profilu Discord."),
            box(self.discord_id,button("Zapisz ID",apply),link),
            hint("W portalu wybierz New Application, utwórz Lunorę, skopiuj Application ID z General Information i wklej powyżej. Kliknij „Zapisz ID” i włącz „Udostępniaj”. Użyj tylko Application ID. Uruchom Discord przed Lunorą."),
            self.discord_status,vertical=True,style="graph"))
        self.sync_presence()

    def equalizer(self):
        self.heading.set_text("Korektor dźwięku")
        state = self.lib.state
        studio = state["studio"]
        curve, custom, builtins, limit = (("studio_eq", "studio_presets", STUDIO_PRESETS, 20)
                                          if studio else ("eq", "presets", PRESETS, 12))

        def select_mode(active):
            state.update(studio=active, enabled=True)
            self.lib.commit()
            self.player.equalize()
            self.show_page("eq")

        modes = box(button("Klasyczny", lambda: select_mode(False), style=None if studio else "selected"),
                    button("Studio C", lambda: select_mode(True), style="selected" if studio else None))
        hint = ("10 niezależnych pasm · Wzorzec C łagodzi górę i podkreśla wyższy bas." if studio else
                "6 pasm · Wybierz Studio C, żeby porównać brzmienie.")
        switch = self.enabled = Gtk.Switch(active=state["enabled"], valign=Gtk.Align.CENTER)
        self.tools.append(label("Włączony"))
        self.tools.append(switch)
        presets = Gtk.FlowBox(selection_mode=Gtk.SelectionMode.NONE, homogeneous=False,
                              min_children_per_line=1, max_children_per_line=8,
                              column_spacing=6, row_spacing=6)
        curves = {**builtins, **state[custom]}
        initial = next((name for name, gains in curves.items() if gains == state[curve]), "Ręcznie")
        value = self.eq_value = label(initial, "accent")
        graph = self.eq_graph = Gtk.DrawingArea(content_height=226, hexpand=True, focusable=True)
        graph.set_cursor_from_name("pointer")
        graph.set_tooltip_text("Przeciągnij punkt lub użyj strzałek, aby zmienić pasmo i poziom.")
        names = ["60 Hz", "150 Hz", "400 Hz", "1 kHz", "2,4 kHz", "15 kHz"]
        if studio:
            names = ["31 Hz","63 Hz","125 Hz","250 Hz","500 Hz","1 kHz","2 kHz","4 kHz","8 kHz","16 kHz"]
        count = len(names)
        ticks = box(gap=0)
        ticks.set_homogeneous(True)
        for text in names:
            tick = label(text, "muted")
            tick.set_xalign(.5)
            ticks.append(tick)
        selected = 0
        chips = []

        def refresh():
            graph.set_sensitive(state["enabled"])
            graph.set_opacity(1 if state["enabled"] else .42)
            ticks.set_opacity(graph.get_opacity())
            for chip, gains in chips:
                change = chip.add_css_class if gains == state[curve] else chip.remove_css_class
                change("selected")
            graph.queue_draw()

        def apply(gains, name, enable=True):
            state[curve] = gains.copy()
            value.set_text(name)
            if enable and not switch.get_active():
                switch.set_active(True)
            else:
                commit()

        def commit(*_):
            state["enabled"] = switch.get_active()
            self.player.equalize()
            refresh()
            self.lib.commit()

        def store(name):
            if name in builtins or name == "Ręcznie":
                self.notice("Wybierz inną nazwę.")
                return
            state[custom][name] = state[curve].copy()
            self.lib.commit()
            self.show_page("eq")

        def draw(area, ctx, width, height):
            import cairo
            top, bottom = 10, height-10
            points = [((i+.5)*width/count, top+(limit-g)*(bottom-top)/(2*limit))
                      for i, g in enumerate(state[curve])]
            ctx.set_line_width(1)
            ctx.set_source_rgba(1,1,1,.13)
            for x, _ in points:
                ctx.move_to(x,top)
                ctx.line_to(x,bottom)
            ctx.move_to(0,height/2)
            ctx.line_to(width,height/2)
            ctx.stroke()
            ctx.move_to(*points[0])
            for (x0,y0),(x1,y1) in zip(points,points[1:]):
                mid = (x0+x1)/2
                ctx.curve_to(mid,y0,mid,y1,x1,y1)
            ctx.set_source_rgb(*self.accent)
            ctx.set_line_width(3)
            ctx.stroke_preserve()
            ctx.line_to(points[-1][0],bottom)
            ctx.line_to(points[0][0],bottom)
            ctx.close_path()
            gradient = cairo.LinearGradient(0,top,0,bottom)
            gradient.add_color_stop_rgba(0,*self.accent,.42)
            gradient.add_color_stop_rgba(1,*self.accent,0)
            ctx.set_source(gradient)
            ctx.fill()
            for i, (x,y) in enumerate(points):
                focused = area.has_focus() and selected == i
                ctx.arc(x,y,7 if focused else 5.5,0,6.284)
                ctx.set_source_rgb(1,1,1)
                ctx.fill_preserve()
                ctx.set_source_rgb(*self.accent)
                ctx.set_line_width(3 if focused else 1)
                ctx.stroke()

        def adjust(gain):
            if not state["enabled"]:
                return
            gain = min(limit, max(-limit, round(gain,1) if studio else int(gain+12.5)-12))
            value.set_text(f"{names[selected]} · {gain:+g} dB")
            if state[curve][selected] != gain:
                state[curve][selected] = gain
                self.player.equalize()
            refresh()

        def begin(gesture,x,y):
            nonlocal selected
            graph.grab_focus()
            selected = max(0,min(count-1,int(count*x/max(1,graph.get_width()))))
            gesture.set_state(Gtk.EventSequenceState.CLAIMED)
            adjust(limit-2*limit*(y-10)/max(1,graph.get_height()-20))

        def drag(gesture,dx,dy):
            ok, _, y = gesture.get_start_point()
            if ok:
                adjust(limit-2*limit*(y+dy-10)/max(1,graph.get_height()-20))

        def key(_, code, *args):
            nonlocal selected
            if code in (Gdk.KEY_Left, Gdk.KEY_Right):
                selected = max(0,min(count-1,selected+(1 if code==Gdk.KEY_Right else -1)))
                adjust(state[curve][selected])
            elif code in (Gdk.KEY_Up, Gdk.KEY_Down):
                adjust(state[curve][selected]+(1 if code==Gdk.KEY_Up else -1))
                self.lib.commit()
            else:
                return False
            return True

        for name, gains in curves.items():
            chip = button(name, lambda g=gains,n=name: apply(g,n))
            chip.get_child().set_ellipsize(Pango.EllipsizeMode.END)
            chip.get_child().set_max_width_chars(20)
            presets.append(chip)
            chips.append((chip,gains))
        graph.set_draw_func(draw)
        graph.connect("notify::has-focus", lambda *_: graph.queue_draw())
        gesture = self.eq_drag = Gtk.GestureDrag()
        gesture.connect("drag-begin", begin)
        gesture.connect("drag-update", drag)
        gesture.connect("drag-end", lambda *_: self.lib.commit())
        graph.add_controller(gesture)
        keys = self.eq_keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", key)
        graph.add_controller(keys)
        switch.connect("notify::active", commit)
        actions = box(button("Zapisz preset", lambda: self.prompt("Nazwa presetu", store)),
                      label("",expand=True), button("Wyzeruj", lambda: apply([0]*count,"0 dB",False)))
        self.body.append(box(modes, Gtk.Label(label=hint, xalign=0, wrap=True, css_classes=["muted"]),
                             presets, box(label(f"+{limit} dB","muted",True),value),
                             graph,ticks,label(f"−{limit} dB","muted"),actions,
                             vertical=True,gap=8,style="graph"))
        refresh()


class App(Gtk.Application):
    def __init__(self):
        super().__init__(application_id=APP, flags=Gio.ApplicationFlags.HANDLES_OPEN)

    def do_activate(self):
        if not self.get_active_window():
            Gtk.Settings.get_default().set_property("gtk-application-prefer-dark-theme", True)
            css = Gtk.CssProvider()
            css.load_from_path(str(ROOT/"style.css"))
            Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
            self.window = Window(self, Library())
        self.window.present()

    def do_open(self, files, count, hint):
        self.do_activate()
        self.window.open_files([f.get_path() for f in files])


if __name__ == "__main__":
    GLib.set_application_name("Lunora")
    sys.exit(App().run(sys.argv))
