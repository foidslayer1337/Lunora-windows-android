"""Opt-in Discord desktop RPC. Only song metadata goes to the local socket."""
import json
import os
from pathlib import Path
import select
import socket
import struct
import threading
import time
import uuid


def valid_id(value):
    return (17 <= len(value) <= 20 and value.isascii() and value.isdecimal()
            and value[0] != "0" and int(value) < 2**64)


def sockets():
    root = Path(os.environ.get("XDG_RUNTIME_DIR", "/tmp"))
    for directory in (root, root/"app/com.discordapp.Discord", Path("/tmp")):
        for i in range(10):
            yield directory/f"discord-ipc-{i}"


def send(pipe, op, value):
    body = value if isinstance(value, bytes) else json.dumps(value).encode()
    pipe.sendall(struct.pack("<II", op, len(body))+body)


def read(pipe, size):
    data = bytearray()
    while len(data) < size:
        chunk = pipe.recv(size-len(data))
        if not chunk:
            raise ConnectionError
        data.extend(chunk)
    return data


def receive(pipe):
    op, size = struct.unpack("<II", read(pipe, 8))
    if size > 1_048_576:
        raise ConnectionError
    return op, bytes(read(pipe, size))


def publish(pipe, track):
    activity = None
    if track:
        _, title, artist, start, duration = track
        times = {"start": start}
        if duration > 0:
            times["end"] = start + duration
        activity = {"type": 2, "details": title[:100], "timestamps": times}
        if artist:
            activity["state"] = artist[:100]
    nonce = uuid.uuid4().hex
    send(pipe, 1, {"cmd": "SET_ACTIVITY", "args": {"pid": os.getpid(), "activity": activity}, "nonce": nonce})
    return nonce


class Presence:
    def __init__(self, paths=sockets):
        self.paths = paths
        self.desired = self.worker = None
        self.stop = threading.Event()
        self.status = "Włącz odtwarzanie"

    def update(self, app_id, song, position, duration):
        if not song or not valid_id(app_id):
            self.desired = None
            return
        start = int(time.time()) - int(max(0, position))
        new = app_id, song["title"].strip(), song.get("artist", "").strip(), start, int(duration)
        old = self.desired
        if not old or old[:3] != new[:3] or abs(old[3]-start)>2 or old[4]!=new[4]:
            self.desired = new
        if self.worker is None:
            self.worker = threading.Thread(target=self.run, daemon=True)
            self.worker.start()

    def connect(self):
        for path in self.paths():
            if not path.is_socket() or path.stat().st_uid != os.getuid():
                continue
            pipe = socket.socket(socket.AF_UNIX)
            pipe.settimeout(2)
            try:
                pipe.connect(str(path))
                return pipe
            except OSError:
                pipe.close()
        raise ConnectionError

    def run(self):
        while not self.stop.is_set():
            track = self.desired
            if not track:
                self.status = "Włącz odtwarzanie"
                self.stop.wait(.35)
                continue
            try:
                with self.connect() as pipe:
                    self.session(pipe, track[0])
            except (OSError, ValueError, TypeError, RecursionError) as error:
                self.status = "Sprawdź Application ID" if isinstance(error, ValueError) else "Oczekiwanie na Discord"
                for _ in range(20):
                    if not self.desired or self.stop.wait(.3):
                        break

    def session(self, pipe, app_id):
        self.status = "Łączenie…"
        send(pipe, 0, {"v": 1, "client_id": app_id})
        sent = pending = None
        deadline = time.monotonic()+5
        after = 0
        ready = False
        while not self.stop.is_set():
            track = self.desired
            if not track or track[0]!=app_id:
                if sent:
                    nonce = publish(pipe, None)
                    # Allow Discord to acknowledge the clear before disconnecting.
                    limit = time.monotonic()+1
                    while time.monotonic() < limit and not self.stop.is_set():
                        if not select.select([pipe], [], [], .2)[0]:
                            continue
                        op, data = receive(pipe)
                        if op==3:
                            send(pipe, 4, data)
                        elif op==2:
                            break
                        elif op==1 and isinstance(reply := json.loads(data), dict) and reply.get("nonce")==nonce:
                            break
                return
            now = time.monotonic()
            if deadline and now>deadline:
                raise TimeoutError
            if ready and not pending and track!=sent and now>=after:
                pending = publish(pipe, track)
                sent, after, deadline = track, now+1, now+5
            if not select.select([pipe], [], [], .3)[0]:
                continue
            op, data = receive(pipe)
            if op==3:
                send(pipe, 4, data)
            elif op==2:
                raise ValueError
            elif op==1:
                event = json.loads(data)
                if not isinstance(event, dict) or event.get("evt")=="ERROR":
                    raise ValueError
                if event.get("evt")=="READY":
                    ready, deadline = True, None
                if pending and event.get("nonce")==pending:
                    pending = deadline = None
                    self.status = "Połączono"

    def close(self):
        self.desired = None
        self.stop.set()
