"""Liquid glass surfaces and the virtual track list.

GTK has no backdrop filter, so the stage draws its own: the part of the page that
lies under the dock is painted again, bent at the rim and blurred. Everything runs
on the Cairo renderer, which keeps the GL driver out of memory.
"""
import colorsys
from collections import OrderedDict

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, GdkPixbuf, GLib, Graphene, Gsk, Gtk

EDGE = 12
SIDE = 212
ROW = 60
NIGHT = (9, 14, 21)


def rect(x, y, width, height):
    return Graphene.Rect().init(x, y, width, height)


def rounded(area, radius):
    shape = Gsk.RoundedRect()
    shape.init_from_rect(area, radius)
    return shape


def rgba(r, g, b, a=1.):
    color = Gdk.RGBA()
    color.red, color.green, color.blue, color.alpha = r, g, b, a
    return color


def stops(*items):
    result = []
    for offset, color in items:
        stop = Gsk.ColorStop()
        stop.offset, stop.color = offset, color
        result.append(stop)
    return result


def shade(hue, saturation, lightness):
    """HSL with the hue in degrees. Returns three values from 0 to 1."""
    r, g, b = colorsys.hls_to_rgb(hue % 360/360, lightness, saturation)
    return r, g, b


def field(path=None, hue=None):
    """Blur a cover, a chosen hue or the colours of the app icon into 24×16 lights.

    Safe to call from a worker.
    """
    w, h = 24, 16
    if path and hue is None:
        source = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), w, h, False)
        data, stride, step = source.get_pixels(), source.get_rowstride(), source.get_n_channels()
        cells = [[tuple(data[y*stride+x*step:y*stride+x*step+3]) for x in range(w)] for y in range(h)]
    else:
        # Deep teal, moonlit mint and sky blue, or the same scene around another hue.
        base, left, right = (30, 58, 72), (52, 130, 110), (40, 76, 160)
        if hue is not None:
            base, left, right = (tuple(255*c for c in shade(*args)) for args in
                                 ((hue, .42, .2), (hue-24, .5, .34), (hue+30, .6, .38)))

        def light(x, y):
            a = max(0, 1-((x-3)**2/110+(y-2)**2/60))
            b = max(0, 1-((x-21)**2/130+(y-13)**2/70))
            return tuple(n+a*l+b*r for n, l, r in zip(base, left, right))
        cells = [[light(x, y) for x in range(w)] for y in range(h)]
    for _ in range(3):
        for horizontal in (True, False):
            cells = [[tuple(sum(cells[y if horizontal else min(h-1, max(0, y+d))]
                                     [min(w-1, max(0, x+d)) if horizontal else x][c]
                                for d in (-2, -1, 0, 1, 2))/5 for c in range(3))
                      for x in range(w)] for y in range(h)]
    return cells


def backdrop(cells, colour=50, light=50):
    """Turn the lights into the picture behind the glass."""
    out = bytearray()
    vividness, brightness = .029*colour, .5+.01*light
    for row in cells:
        for pixel in row:
            grey = sum(pixel)/3
            vivid = [max(0, grey+vividness*(c-grey)) for c in pixel]
            # Bright covers are pulled down so white text keeps its contrast.
            gain = brightness*min(.62, 74/max(1, max(vivid)))
            out.extend(int(min(255, n+c*gain)) for n, c in zip(NIGHT, vivid))
    w, h = len(cells[0]), len(cells)
    small = GdkPixbuf.Pixbuf.new_from_bytes(GLib.Bytes.new(bytes(out)), GdkPixbuf.Colorspace.RGB, False, 8, w, h, w*3)
    return small.scale_simple(240, 160, GdkPixbuf.InterpType.HYPER)


class Artwork:
    """Decode only the covers that are on screen and keep a handful of recent ones."""

    def __init__(self, icon, fetch, background, limit=48):
        self.icon, self.fetch, self.background, self.limit = icon, fetch, background, limit
        self.cache = OrderedDict()
        self.queue = []
        self.waiting = {}
        self.loads = 0

    def show(self, image, url, size):
        key = image.art_key = (url, size*image.get_scale_factor()) if url else None
        image.set_pixel_size(size)
        if key in self.cache:
            self.cache.move_to_end(key)
            image.set_from_paintable(self.cache[key])
            return
        image.set_from_icon_name(self.icon)
        if key:
            if key not in self.waiting:
                self.waiting[key] = []
                self.queue.append(key)
            self.waiting[key].append(image)
            self.pump()

    def pump(self):
        # Newest first: after a fast scroll the visible rows come before the skipped ones.
        while self.loads < 3 and self.queue:
            key = self.queue.pop()
            if any(image.art_key == key for image in self.waiting[key]):
                self.loads += 1
                self.load(key)
            else:
                del self.waiting[key]

    def load(self, key):
        url, size = key

        def read():
            path = self.fetch(url, size)
            return path and GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), size, size, True)

        def finish(pixbuf):
            self.loads -= 1
            images = self.waiting.pop(key)
            if isinstance(pixbuf, GdkPixbuf.Pixbuf):
                texture = self.cache[key] = Gdk.Texture.new_for_pixbuf(pixbuf)
                if len(self.cache) > self.limit:
                    self.cache.popitem(last=False)
                for image in images:
                    if image.art_key == key:
                        image.set_from_paintable(texture)
            self.pump()
        self.background(read, finish, finish)


class Stage(Gtk.Widget):
    """Backdrop, page, sidebar, dock and message pill in one glass stack.

    In cinema mode a large cover takes the place of the page and the sidebar.
    """

    def __init__(self, page, side, dock, toast, poster):
        super().__init__(hexpand=True, vexpand=True)
        self.page, self.side, self.dock, self.toast, self.poster = page, side, dock, toast, poster
        self.floating = [side, toast, dock]
        for child in (page, poster, *self.floating):
            child.set_parent(self)
        poster.set_child_visible(False)
        self.light = None
        self.frost = .5
        self.cinema = self.quiet = False
        self.areas = {}
        self.paint(backdrop(field()))

    def set_cinema(self, on):
        self.cinema, self.quiet = on, False
        self.poster.set_child_visible(on)
        for child in (self.page, self.side):
            child.set_child_visible(not on)
        self.queue_allocate()

    def set_quiet(self, on):
        """Leave only the cover on screen while nobody moves the pointer."""
        if self.quiet != on:
            self.quiet = on
            self.queue_draw()

    @property
    def below(self):
        return self.poster if self.cinema else self.page

    def paint(self, pixbuf):
        self.light = Gdk.Texture.new_for_pixbuf(pixbuf)
        self.queue_draw()

    def do_get_request_mode(self):
        return Gtk.SizeRequestMode.CONSTANT_SIZE

    def do_measure(self, orientation, for_size):
        across = orientation == Gtk.Orientation.HORIZONTAL
        sizes = [child.measure(orientation, -1)[0] for child in (self.page, self.side, self.dock)]
        least = max(sizes[0], sizes[2]+2*EDGE)+SIDE+EDGE if across else max(460, sizes[1]+2*EDGE)
        return least, max(least, 1080 if across else 720), -1, -1

    def place(self, child, x, y, width, height):
        self.areas[child] = rect(x, y, width, height)
        child.allocate(width, height, -1, Gsk.Transform().translate(Graphene.Point().init(x, y)))

    def do_size_allocate(self, width, height, baseline):
        left = 0 if self.cinema else SIDE+EDGE
        if not self.cinema:
            self.place(self.page, left, 0, width-left, height)
            self.place(self.side, EDGE, EDGE, SIDE, height-2*EDGE)
        tall = self.dock.measure(Gtk.Orientation.VERTICAL, -1)[1]
        wide = min(820 if self.cinema else 980, width-left-2*EDGE)
        if self.cinema:
            self.poster.measure(Gtk.Orientation.HORIZONTAL, -1)
            self.place(self.poster, 0, 0, width, max(1, height-tall-2*EDGE))
        x = left+(width-left-wide)//2
        self.place(self.dock, x, height-tall-EDGE, wide, tall)
        if self.toast.get_visible():
            note = min(wide, self.toast.measure(Gtk.Orientation.HORIZONTAL, -1)[1])
            depth = self.toast.measure(Gtk.Orientation.VERTICAL, note)[1]
            self.place(self.toast, left+(width-left-note)//2, height-tall-2*EDGE-depth, note, depth)

    def do_snapshot(self, snapshot):
        width, height = self.get_width(), self.get_height()
        whole = rect(0, 0, width, height)
        window = self.get_root()
        corner = 0 if window.is_maximized() or window.is_fullscreen() else 14
        snapshot.push_rounded_clip(rounded(whole, corner))
        snapshot.append_scaled_texture(self.light, Gsk.ScalingFilter.LINEAR, whole)
        snapshot.pop()
        self.snapshot_child(self.below, snapshot)
        if self.cinema:
            if not self.quiet:
                self.float(snapshot, whole, (self.toast, self.dock))
            return
        # Rows dissolve before they reach the bottom edge under the dock.
        dock = self.areas[self.dock]
        top, bottom = dock.get_y()+8, height
        self.fade(snapshot, whole, SIDE+EDGE, top, bottom, corner)
        scroll = self.page.get_last_child()
        if scroll.get_vadjustment().get_value() > 0:
            ok, area = scroll.compute_bounds(self)
            if ok:
                self.fade(snapshot, whole, SIDE+EDGE, area.get_y()+26, area.get_y(), corner)
        self.float(snapshot, whole, self.floating)

    def float(self, snapshot, whole, children):
        for child in children:
            if not child.get_visible():
                continue
            area = self.areas[child]
            radius = 26 if child is self.side else min(30, area.get_height()/2)
            self.glass(snapshot, area, radius, whole, child is not self.side)
            self.snapshot_child(child, snapshot)

    def fade(self, snapshot, whole, x, start, end, corner):
        """Dissolve the page into the backdrop between two heights."""
        area = rect(x, min(start, end), whole.get_width()-x, abs(end-start))
        snapshot.push_mask(Gsk.MaskMode.ALPHA)
        snapshot.append_linear_gradient(area, Graphene.Point().init(x, start), Graphene.Point().init(x, end),
                                        stops((0, rgba(0, 0, 0, 0)), (.75, rgba(0, 0, 0, 1)), (1, rgba(0, 0, 0, 1))))
        snapshot.pop()
        snapshot.push_rounded_clip(rounded(whole, corner))
        snapshot.append_scaled_texture(self.light, Gsk.ScalingFilter.LINEAR, whole)
        snapshot.pop()
        snapshot.pop()

    def glass(self, snapshot, area, radius, whole, lens):
        x, y, w, h = area.get_x(), area.get_y(), area.get_width(), area.get_height()
        shape = rounded(area, radius)
        snapshot.append_outset_shadow(shape, rgba(0, .01, .04, .34), 0, 8, 0, 22)
        snapshot.push_rounded_clip(shape)
        if lens:
            snapshot.append_scaled_texture(self.light, Gsk.ScalingFilter.LINEAR, whole)
            # The rim gathers light from a wider area, like the edge of a thick lens.
            snapshot.save()
            snapshot.translate(Graphene.Point().init(x+w/2, y+h/2))
            snapshot.scale(.93, .62)
            snapshot.translate(Graphene.Point().init(-x-w/2, -y-h/2))
            snapshot.push_blur(3)
            self.snapshot_child(self.below, snapshot)
            snapshot.pop()
            snapshot.restore()
            inner = rect(x+5, y+5, w-10, h-10)
            snapshot.push_rounded_clip(rounded(inner, radius-5))
            snapshot.append_scaled_texture(self.light, Gsk.ScalingFilter.LINEAR, whole)
            snapshot.push_blur(4+32*self.frost)
            self.snapshot_child(self.below, snapshot)
            snapshot.pop()
            snapshot.append_color(rgba(.03, .055, .085, .2+.6*self.frost), inner)
            snapshot.pop()
        snapshot.append_linear_gradient(
            area, Graphene.Point().init(x, y), Graphene.Point().init(x+w*.3, y+h),
            stops(*((at, rgba(1, 1, 1, light*(.4+1.2*self.frost)))
                    for at, light in ((0, .17), (.45, .055), (1, .1)))))
        snapshot.pop()
        path = Gsk.PathBuilder()
        path.add_rounded_rect(rounded(rect(x+.6, y+.6, w-1.2, h-1.2), radius-.6))
        snapshot.push_stroke(path.to_path(), Gsk.Stroke.new(1.2))
        snapshot.append_linear_gradient(
            area, Graphene.Point().init(x, y), Graphene.Point().init(x+w, y+h),
            stops((0, rgba(1, 1, 1, .72)), (.22, rgba(1, 1, 1, .2)), (.5, rgba(1, 1, 1, .1)),
                  (.8, rgba(1, 1, 1, .18)), (1, rgba(1, 1, 1, .5))))
        snapshot.pop()


class SongRow(Gtk.Box):
    def __init__(self, view):
        super().__init__(spacing=2, css_classes=["row"])
        self.index = -1
        self.image = Gtk.Image(css_classes=["art"], overflow=Gtk.Overflow.HIDDEN)
        self.title, self.artist = view.label("", "bold", True), view.label("", "muted", True)
        self.time = view.label("", "time")
        text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=1, valign=Gtk.Align.CENTER)
        text.append(self.title)
        text.append(self.artist)
        inside = Gtk.Box(spacing=13)
        for item in (self.image, text, self.time):
            inside.append(item)
        self.play = Gtk.Button(child=inside, css_classes=["song"], hexpand=True)
        self.play.connect("clicked", lambda _: view.play(self.index))
        self.more = Gtk.Button(icon_name="view-more-symbolic", tooltip_text="Opcje utworu", valign=Gtk.Align.CENTER)
        self.more.connect("clicked", lambda b: view.menu(self.index, b))
        self.append(self.play)
        self.append(self.more)


class TrackList(Gtk.Widget):
    """A list of any length backed by the dozen or so rows that fit on screen."""

    def __init__(self, songs, scroll, art, label, clock, play, menu, playing):
        super().__init__(hexpand=True, margin_top=4)
        self.songs, self.scroll, self.art = songs, scroll, art
        self.label, self.clock, self.play, self.menu, self.playing = label, clock, play, menu, playing
        self.rows = {}
        self.spare = []
        self.pending = 0
        adjust = scroll.get_vadjustment()
        self.handlers = [(adjust, adjust.connect("value-changed", lambda _: self.sync())),
                         (adjust, adjust.connect("notify::page-size", lambda *_: self.schedule()))]
        self.fill(0, 14)

    def close(self):
        """Detach from the page scroller. Called when the page is replaced."""
        for item, handler in self.handlers:
            item.disconnect(handler)
        self.handlers = []
        if self.pending:
            GLib.source_remove(self.pending)
            self.pending = 0
        for row in [*self.rows.values(), *self.spare]:
            row.unparent()
        self.rows, self.spare = {}, []

    def schedule(self):
        # Row changes inside an allocation have to wait for the next turn of the loop.
        if not self.pending and self.handlers:
            self.pending = GLib.idle_add(self.settle)

    def settle(self):
        self.pending = 0
        self.sync()
        return False

    def sync(self):
        if not self.handlers or not self.get_height():
            return
        # Measure against the scrolled page. Its own position is only updated by the next layout.
        ok, point = self.compute_point(self.scroll.get_child().get_child(), Graphene.Point().init(0, 0))
        if ok:
            top = self.scroll.get_vadjustment().get_value()-point.y
            self.fill(int(top//ROW)-2, int((top+self.scroll.get_height())//ROW)+3)

    def fill(self, first, last):
        first, last = max(0, first), min(len(self.songs), max(last, 1))
        for index in [i for i in self.rows if not first <= i < last]:
            row = self.rows.pop(index)
            row.set_child_visible(False)
            self.spare.append(row)
        changed = False
        for index in range(first, last):
            if index not in self.rows:
                row = self.spare.pop() if self.spare else SongRow(self)
                if not row.get_parent():
                    row.set_parent(self)
                row.set_child_visible(True)
                self.rows[index] = row
                self.bind(row, index)
                changed = True
        if changed:
            self.queue_allocate()

    def bind(self, row, index):
        song = self.songs[index]
        row.index = index
        row.title.set_text(song["title"])
        row.artist.set_text(song["artist"])
        row.time.set_text(self.clock(song["duration"]) if song["duration"] else "–:––")
        row.play.set_tooltip_text(song["title"]+" · "+song["artist"])
        self.art.show(row.image, song.get("image"), 44)
        self.mark(row, song)

    def mark(self, row, song):
        (row.add_css_class if self.playing(song) else row.remove_css_class)("current")

    def highlight(self):
        for index, row in self.rows.items():
            self.mark(row, self.songs[index])

    def refresh(self):
        """Show edits to the same song list without losing the scroll position."""
        for index in [i for i in self.rows if i >= len(self.songs)]:
            row = self.rows.pop(index)
            row.set_child_visible(False)
            self.spare.append(row)
        for index, row in self.rows.items():
            self.bind(row, index)
        self.queue_resize()
        self.schedule()

    def visible(self):
        return [(self.rows[i], self.songs[i]) for i in sorted(self.rows)]

    def do_get_request_mode(self):
        return Gtk.SizeRequestMode.CONSTANT_SIZE

    def do_measure(self, orientation, for_size):
        size = 320 if orientation == Gtk.Orientation.HORIZONTAL else ROW*len(self.songs)
        return size, size, -1, -1

    def do_size_allocate(self, width, height, baseline):
        for index, row in self.rows.items():
            row.measure(Gtk.Orientation.HORIZONTAL, -1)
            row.allocate(width, ROW-4, -1, Gsk.Transform().translate(Graphene.Point().init(0, index*ROW)))
        self.schedule()

    def do_snapshot(self, snapshot):
        for row in self.rows.values():
            self.snapshot_child(row, snapshot)
