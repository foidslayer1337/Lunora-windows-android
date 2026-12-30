"""Playlists must survive a new version, a damaged file and a lost file."""
import json
import os
import sys
import tempfile
import time
from pathlib import Path
sys.path.insert(0, os.environ.get("LUNORA_APP", "/app/lib/lunora"))
from library import Library

song = dict(id="sc:1", title="Zażółć", artist="Gęśl", duration=61)
with tempfile.TemporaryDirectory() as folder:
    path = Path(folder)/"library.json"
    # A file written by 2.4.2, before backups existed.
    path.write_text(json.dumps(dict(lists=[dict(name="Stara", songs=[song], missing=[], source=None, shuffle=False)],
                                    volume=.3, stats={"sc:1": dict(song=song, seconds=9)})), encoding="utf-8")
    old = Library(path)
    assert old.lists[0]["name"] == "Stara" and old.state["volume"] == .3 and not old.notice
    assert len(old.backups()) == 1
    old.create("Nowa")
    assert [p["name"] for p in Library(path).lists] == ["Stara", "Nowa"]
    assert len(old.backups()) == 1, "one copy a day"
    for damaged in (b"", b'{"lists": [', b"[]", b'{"lists": 3}', b"\xff\xfe\x00"):
        path.write_bytes(damaged)
        back = Library(path)
        assert back.lists[0]["songs"] == [song] and back.notice, damaged
        assert any(f.read_bytes() == damaged for f in Path(folder).glob("library-damaged-*.json"))
        assert not Library(path).notice, "restored once"
    path.unlink()
    assert Library(path).lists[0]["name"] == "Stara"
    # A damaged newest copy falls back to the one before it.
    (Path(folder)/"backups"/"library-29991231.json").write_text("{")
    path.unlink()
    assert Library(path).lists[0]["name"] == "Stara"
    for day in range(10, 20):
        (Path(folder)/"backups"/f"library-202001{day}.json").write_text("{}")
    assert len(Library(path).backups()) == 5
    assert (Path(folder)/"backups"/time.strftime("library-%Y%m%d.json")).exists()
with tempfile.TemporaryDirectory() as folder:
    new = Library(Path(folder)/"library.json")
    assert not new.lists and not new.notice and not new.backups()
print("PASS playlists kept across update, damaged file, missing file")
