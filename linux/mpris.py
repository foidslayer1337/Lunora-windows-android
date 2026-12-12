"""Expose the running session to KDE Plasma, GNOME and media keys."""
import hashlib
from pathlib import Path
from gi.repository import Gio, GLib

BUS = "org.mpris.MediaPlayer2"
PLAYER = BUS+".Player"
PATH = "/org/mpris/MediaPlayer2"
V = GLib.Variant


class Mpris:
    def __init__(self, window, player):
        self.window, self.player = window, player
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.previous = {}
        self.registrations = []
        self.actions = {"Raise": window.present, "Quit": window.close,
                        "Next": lambda: player.skip(1), "Previous": lambda: player.skip(-1),
                        "PlayPause": player.toggle, "Pause": lambda: player.active and player.toggle(),
                        "Play": lambda: not player.active and player.toggle(), "Stop": self.stop}
        for interface, actions in [(BUS, ("Raise", "Quit")), (PLAYER, tuple(self.actions)[2:])]:
            xml = f'<node><interface name="{interface}">'
            for action in actions:
                xml += f'<method name="{action}"/>'
            if interface == PLAYER:
                xml += ('<method name="Seek"><arg type="x" direction="in"/></method>'
                        '<method name="SetPosition"><arg type="o" direction="in"/><arg type="x" direction="in"/></method>'
                        '<signal name="Seeked"><arg type="x"/></signal>')
            for key, v in self.props(interface).items():
                access = "readwrite" if key == "Volume" else "read"
                xml += f'<property name="{key}" type="{v.get_type_string()}" access="{access}"/>'
            info = Gio.DBusNodeInfo.new_for_xml(xml+'</interface></node>').interfaces[0]
            self.registrations.append(self.bus.register_object(PATH, info, self.invoke, self.get, self.set))
        self.owner = Gio.bus_own_name_on_connection(self.bus, BUS+".Lunora", Gio.BusNameOwnerFlags.NONE, None, None)

    def stop(self):
        self.player.stop()
        self.player.changed()

    def props(self, interface):
        if interface == BUS:
            return dict(Identity=V("s","Lunora"), CanQuit=V("b",True), CanRaise=V("b",True),
                        HasTrackList=V("b",False), SupportedUriSchemes=V("as",[]),
                        SupportedMimeTypes=V("as",[]), DesktopEntry=V("s","io.github.foidslayer1337.Lunora"))
        p = self.player
        song = p.song
        meta = {}
        if song:
            token = hashlib.sha256(song["id"].encode()).hexdigest()
            meta = {"mpris:trackid": V("o", "/lunora/t"+token), "xesam:title": V("s",song["title"]),
                    "xesam:artist": V("as",[song["artist"]]), "mpris:length": V("x",int(p.duration*1e6))}
            art = song.get("image")
            if art:
                meta["mpris:artUrl"] = V("s",Path(art).as_uri() if art.startswith("/") else art)
        return dict(PlaybackStatus=V("s","Playing" if p.active else "Paused" if p.ready else "Stopped"),
                    Metadata=V("a{sv}",meta), Volume=V("d",p.lib.state["volume"]),
                    Position=V("x",int(p.position*1e6)), CanGoNext=V("b",bool(song)),
                    CanGoPrevious=V("b",bool(song)), CanControl=V("b",True),
                    CanPlay=V("b",bool(song)), CanPause=V("b",bool(song)), CanSeek=V("b",bool(p.ready and p.duration)),
                    Rate=V("d",1.), MaximumRate=V("d",1.), MinimumRate=V("d",1.))

    def get(self, conn, sender, path, interface, name):
        return self.props(interface)[name]

    def set(self, conn, sender, path, interface, name, value):
        if name != "Volume":
            return False
        self.window.volume.set_value(value.unpack()*100)
        return True

    def invoke(self, conn, sender, path, interface, name, args, reply):
        if name in self.actions:
            self.actions[name]()
        elif self.player.song:
            values = args.unpack()
            current = self.props(PLAYER)["Metadata"].unpack()["mpris:trackid"]
            if name == "Seek" or current == values[0]:
                target = values[-1]/1e6 + (self.player.position if name == "Seek" else 0)
                if self.player.seek(target):
                    conn.emit_signal(None, PATH, PLAYER, "Seeked", V("(x)", (int(self.player.position*1e6),)))
        reply.return_value(None)

    def notify(self):
        props = self.props(PLAYER)
        diff = {k:v for k,v in props.items() if k != "Position" and v != self.previous.get(k)}
        self.previous = props
        if diff:
            self.bus.emit_signal(None, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                                 V("(sa{sv}as)", (PLAYER,diff,[])))
