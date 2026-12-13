import json
from pathlib import Path
import socket
import sys
import tempfile
import time

sys.path.insert(0, "/app/lib/lunora")
from presence import Presence, valid_id, send, receive


def packet(op=1):
    frame, data = receive(client)
    assert frame == op
    return json.loads(data)


def activity():
    command = packet()
    assert command["cmd"]=="SET_ACTIVITY"
    send(client, 1, {"nonce":command["nonce"]})
    return command["args"]["activity"]


app_id = "123456789012345678"
track = {"title":"Pełnia","artist":"Test","id":"file:///private/one.mp3"}
assert valid_id(app_id) and not valid_id("wrong")
with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as server:
    path = Path(tmp)/"discord-ipc-0"
    server.bind(str(path))
    server.listen(1)
    server.settimeout(8)
    rpc = Presence(lambda: [path])
    rpc.update("",track,0,180)
    assert rpc.worker is None
    rpc.update(app_id,track,5,180)
    with server.accept()[0] as client:
        client.settimeout(4)
        assert packet(0)=={"v":1,"client_id":app_id}
        send(client,1,{"evt":"READY"})
        first = activity()
        assert first["type"]==2 and first["details"]=="Pełnia" and first["state"]=="Test"
        assert "private" not in str(first)
        assert first["timestamps"]["end"]-first["timestamps"]["start"]==180
        send(client,3,{"ping":1})
        assert packet(4)=={"ping":1}
        rpc.update(app_id,track,70,180)
        assert activity()["timestamps"]["start"] < first["timestamps"]["start"]-60
        rpc.update(app_id,dict(track,title="Second"),0,99)
        assert activity()["details"]=="Second"
        rpc.update(app_id,None,0,0)
        assert activity() is None
    rpc.close()
    rpc.worker.join(2)
    assert not rpc.worker.is_alive()
print("PASS Discord handshake, listening activity, privacy, ping, seek, skip and clear")
