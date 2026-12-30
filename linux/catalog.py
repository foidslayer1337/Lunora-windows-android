"""Short-lived resolver processes. Only metadata and cover thumbnails go to disk."""
import functools
import hashlib
import json
import os
import random
import shutil
import re
import subprocess
import sys
import threading
import time
import unicodedata
from pathlib import Path
from urllib.parse import quote, urlsplit
from urllib.request import Request, urlopen

from library import CACHE, save

ROOT = Path(__file__).resolve().parent
RESOLVER = ROOT/"resolver"
SLOTS = threading.BoundedSemaphore(2)


def request(url, limit=2_000_000):
    with urlopen(Request(url, headers={"User-Agent": "Mozilla/5.0 Lunora/2.2"}), timeout=10) as r:
        data = r.read(limit+1)
        if len(data) > limit:
            raise ValueError("Za duża odpowiedź serwera.")
        return data


@functools.cache
def bytecode():
    """Compile the resolver once per release instead of on every search and track change.

    Flatpak gives all files the same timestamp, so Python could mistake stale bytecode
    for current. A directory named after the resolver version rules that out.
    """
    release = re.search(r"__version__ = '([\w.]+)'", (RESOLVER/"yt_dlp/version.py").read_text(encoding="utf-8"))
    folder = CACHE/"bytecode"/f"{release[1] if release else 'unknown'}-{sys.implementation.cache_tag}"
    if not folder.exists():
        shutil.rmtree(folder.parent, ignore_errors=True)
        folder.mkdir(parents=True, exist_ok=True)
    return dict(os.environ, PYTHONPYCACHEPREFIX=str(folder))


def extract(*args):
    with SLOTS:
        result = subprocess.run([sys.executable, RESOLVER, "--ignore-config", "--simulate",
                                 "--cache-dir", CACHE/"resolver", "--encoding", "utf-8",
                                 "--no-warnings", "--socket-timeout", "8", "--retries", "1",
                                 "--dump-single-json", *args], capture_output=True, timeout=40, env=bytecode())
    if result.returncode:
        raise OSError("SoundCloud nie udostępnił wyniku. Spróbuj ponownie.")
    return json.loads(result.stdout)


def metadata(mode, value):
    data = extract("--plugin-dirs", ROOT/"catalog", "--flat-playlist", "--", f"lunora:{mode}:{value}")
    rows = []
    for e in data["entries"]:
        if not e or not re.fullmatch(r"[0-9]{1,16}", str(e.get("id"))) or not e.get("title"):
            continue
        try:
            bpm = float(e.get("lunora_bpm") or 0)
        except (ValueError, TypeError):
            bpm = 0
        images = [item["url"] for item in (e.get("thumbnails") or []) if item.get("url")]
        image = e.get("thumbnail") or (images[-1] if images else "")
        rows.append(dict(id=str(e["id"]), title=e["title"], artist=e.get("uploader") or "SoundCloud",
                         duration=e.get("duration") or 0, image=image,
                         genre=e.get("lunora_genre") or "", tags=e.get("lunora_tags") or [],
                         bpm=bpm if 35 <= bpm <= 300 else 0, wave=e.get("lunora_wave") or "",
                         seed=e.get("lunora_seed")))
    return rows


def spotify(text, kind):
    match = re.fullmatch(rf"(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?(?:embed/)?{kind}/|spotify:{kind}:)([A-Za-z0-9]{{22}})/?(?:[?#].*)?", text.strip())
    return match and match[1]


def search(text):
    key = spotify(text, "track")
    if key:
        text = json.loads(request("https://open.spotify.com/oembed?url=https://open.spotify.com/track/"+key))["title"]
    return metadata("search", quote(text.strip(), safe=""))


def playlist_id(text):
    text = text.strip()
    if len(text) > 2048:
        return None
    key = spotify(text, "playlist")
    if key:
        return key
    try:
        uri = urlsplit(text)
        if uri.scheme != "https" or uri.username is not None or uri.port not in (443, None):
            return None
        host, path = uri.hostname, uri.path.rstrip("/")
    except ValueError:
        return None
    if host in ("youtube.com","music.youtube.com","m.youtube.com","www.youtube.com","youtu.be"):
        if (host == "youtu.be" and re.fullmatch(r"/[\w-]{11}",path)) or (
                host != "youtu.be" and path in ("/playlist","/watch")):
            match = re.search(r"(?:^|&)list=([a-zA-Z0-9_-]{10,128})(?:&|$)", uri.query)
            if match:
                return "yt:"+match[1]
    if host == "music.apple.com" and re.fullmatch(r"/[a-zA-Z]{2}/playlist/(?:[A-Za-z0-9%._~-]+/)?pl\.[A-Za-z0-9_-]{5,128}",path):
        return "am:"+path
    if host in ("soundcloud.com","www.soundcloud.com","m.soundcloud.com") and re.fullmatch(r"/[\w-]+/sets/[\w-]+",path):
        return "sc:"+path
    if host == "on.soundcloud.com" and re.fullmatch(r"/[a-zA-Z0-9_-]{4,80}",path):
        return "short:"+path


def provider(key):
    if not key:
        return ""
    return {"yt":"YouTube Music","am":"Apple Music","sc":"SoundCloud",
            "short":"SoundCloud"}.get(key.partition(":")[0], "Spotify")


def identity(key):
    return "am:"+key.rsplit("/",1)[-1] if key and key.startswith("am:") else key


def original(key):
    if re.fullmatch("[a-zA-Z0-9]{22}",key):
        return "https://open.spotify.com/track/"+key
    if re.fullmatch("yt:[a-zA-Z0-9_-]{11}",key):
        return "https://music.youtube.com/watch?v="+key[3:]
    if re.fullmatch("am:[a-zA-Z]{2}/[0-9]{1,20}",key):
        return "https://music.apple.com/"+key[3:5]+"/song/"+key[6:]
    if re.fullmatch("sc:[0-9]{1,16}",key):
        return "https://api.soundcloud.com/tracks/"+key[3:]


def apple_list(html, region):
    script = re.search(r"""<script\b[^>]*\bid=["']serialized-server-data["'][^>]*>(.*?)</script>""", html, re.S)
    if not script:
        raise ValueError("Apple Music nie udostępnia podglądu tej playlisty.")
    data = json.loads(script[1])
    pages = data if isinstance(data,list) else data.get("data",[])
    name = "Apple Music"
    rows = []
    for page in pages:
        for section in (page.get("data") or {}).get("sections",[]):
            for item in section.get("items") or []:
                if section.get("itemKind") == "containerDetailHeaderLockup":
                    name = item.get("title") or name
                if section.get("itemKind") != "trackLockup":
                    continue
                song = str((item.get("contentDescriptor") or {}).get("identifiers",{}).get("storeAdamID",""))
                if not re.fullmatch("[0-9]{1,20}",song) or not item.get("title"):
                    continue
                artist = item.get("artistName") or ", ".join(t.get("title","") for t in item.get("subtitleLinks") or [])
                rows.append(dict(title=item["title"],artist=artist,key="am:"+region+"/"+song))
        if rows:
            return name, rows
    raise ValueError("Brak utworów w publicznym podglądzie Apple Music.")


def flat_list(data, youtube):
    rows = []
    for entry in data.get("entries") or []:
        if not entry:
            continue
        track = str(entry.get("id",""))
        title = entry.get("title") or ""
        if not youtube:
            if re.fullmatch("[0-9]{1,16}",track):
                rows.append(dict(key="sc:"+track,title=title or "Nagranie "+track,artist="SoundCloud"))
            continue
        if not re.fullmatch("[a-zA-Z0-9_-]{11}",track) or title in ("","[Deleted video]","[Private video]"):
            continue
        artist = re.sub(r"(?: - Topic|VEVO)$","",entry.get("uploader") or entry.get("channel") or "",flags=re.I)
        title = re.sub(r"\s*[\[(](?:official\s+)?(?:music\s+video|audio|video|lyric video|lyrics|visualizer|hd|4k)[\])]\s*$","",title,flags=re.I)
        parts = re.split(r"\s+[-–—]\s+",title,1)
        if len(parts)==2:
            artist,title = parts
        rows.append(dict(key="yt:"+track,title=title.strip(),artist=artist.strip()))
    if not rows:
        raise ValueError("Brak dostępnych utworów. Wklej link do publicznej playlisty.")
    return data.get("title") or ("YouTube Music" if youtube else "SoundCloud"), rows


def playlist(key):
    if key.startswith("am:"):
        return apple_list(request("https://music.apple.com"+key[3:], 12_000_000).decode(), key[4:6])
    if ":" in key:
        youtube = key.startswith("yt:")
        if youtube:
            url = "https://www.youtube.com/playlist?list="+key[3:]
        elif key.startswith("short:"):
            url = "https://on.soundcloud.com"+key[6:]
        else:
            url = "https://soundcloud.com"+key[3:]
        try:
            return flat_list(extract("--flat-playlist","--yes-playlist","--",url),youtube)
        except (OSError,subprocess.TimeoutExpired) as exc:
            raise ValueError(provider(key)+" nie zwrócił publicznej playlisty. Sprawdź link, dostęp i połączenie.") from exc
    page = request("https://open.spotify.com/embed/playlist/"+key).decode()
    script = re.search(r'<script\b[^>]*id="__NEXT_DATA__"[^>]*>(.*?)</script>', page, re.S)
    if not script:
        raise ValueError("Nie udało się otworzyć publicznego podglądu Spotify.")
    entity = json.loads(script[1])["props"]["pageProps"]["state"]["data"]["entity"]
    rows = [dict(title=t["title"], artist=t.get("subtitle") or "", key=spotify(t["uri"], "track"))
            for t in entity["trackList"] if spotify(t.get("uri", ""), "track")]
    if not rows:
        raise ValueError("Brak utworów w podglądzie Spotify.")
    return entity["title"], rows


def words(value):
    return set(re.findall(r"[^\W_]+", "".join(c for c in unicodedata.normalize("NFKD", value.casefold())
                                              if not unicodedata.combining(c))))


def match(row, candidates):
    title = words(row["title"])
    artist = words(re.split("[,;·]", row["artist"])[0])
    versions = set("remix cover slowed sped instrumental nightcore live edit".split())
    valid = []
    for song in candidates:
        name, by = words(song["title"]), words(song["artist"])
        if title and artist and title <= name and artist <= name | by and versions & title == versions & name:
            valid.append((len(title)/len(name) + (artist == by), song))
    return max(valid, key=lambda x: x[0])[1] if valid else None


def resolve(key, saver=False):
    if not re.fullmatch("[0-9]{1,16}", key):
        raise ValueError("Błędny identyfikator.")
    audio = "bestaudio[format_id!=download][ext~='^(m4a|aac|mp3|opus|ogg|webm|mp4)$']"
    info = extract("--no-playlist", "-f", audio+"[format_id!*=preview]/"+audio,
                   "--format-sort-force", "-S", "abr:96,tbr:96,+size,proto" if saver else "quality,abr,tbr,asr,proto", "--",
                   "https://api.soundcloud.com/tracks/"+key)
    if not info.get("url", "").startswith("https://"):
        raise ValueError("Brak strumienia audio.")
    codec = info.get("acodec")
    if codec in (None, "", "none", "unknown"):
        codec = info.get("ext") or ""
    if codec.startswith("mp4a"):
        codec = "AAC"
    label = "SoundCloud" + (" · "+codec.upper() if codec else "")
    rate = info.get("abr") or info.get("tbr")
    if isinstance(rate, (int, float)) and rate > 0:
        label += f" · {rate:.0f} kb/s"
    return info["url"], info.get("http_headers") or {}, label


def cover(url, size=300):
    # Rows need 44 pixels. The 100-pixel file is several times smaller than the full cover.
    if not url.startswith("https://") or not (urlsplit(url).hostname or "").endswith(".sndcdn.com"):
        return None
    edge = "large" if size <= 100 else "t300x300" if size <= 300 else "t500x500"
    url = re.sub(r"-(original|t\d+x\d+|large|crop)\.(png|jpe?g)$", f"-{edge}.jpg", url)
    directory = CACHE/"art"
    directory.mkdir(parents=True, exist_ok=True)
    path = directory/hashlib.sha256(url.encode()).hexdigest()
    if not path.exists():
        data = request(url, 450_000)
        if not data.startswith((b"\xff\xd8", b"\x89PNG")):
            return None
        temp = path.with_suffix("."+str(threading.get_ident()))
        temp.write_bytes(data)
        temp.replace(path)
        files = list(directory.glob("*"))
        if len(files) > 600:
            for old in sorted(files, key=lambda p: p.stat().st_mtime)[:60]:
                old.unlink(missing_ok=True)
    return path


def shape(url):
    if re.fullmatch(r"https://wave\.sndcdn\.com/[\w-]+\.json", url):
        try:
            samples = json.loads(request(url, 16384))["samples"]
            peak = max(1, sorted(samples)[int(len(samples)*.95)])
            a = [min(1, x/peak) for x in samples]
            return (sum(a)/len(a), sum(x < .4 for x in a)/len(a),
                    sum(abs(x-y) for x, y in zip(a, a[1:]))/len(a))
        except (OSError, ValueError, TypeError, KeyError, IndexError):
            pass


def score(a, b):
    genre = words(a["genre"]) & words(b["genre"])
    tags = words(" ".join(a["tags"])) & words(" ".join(b["tags"]))
    result = 3*bool(genre) + min(3, len(tags)) + (b["seed"] == a["id"])
    if a["bpm"] and b["bpm"]:
        diff = min(abs(a["bpm"]*x-b["bpm"]) for x in (.5, 1, 2))
        result += max(0, 2-diff/10)
    return result


def discover(songs, refresh=False):
    ids = sorted({s["id"] for s in songs if s["id"].isdigit()})
    if not ids:
        return []
    path = CACHE/"feed.json"
    if not refresh and path.exists() and time.time()-path.stat().st_mtime < 86400:
        try:
            previous = json.loads(path.read_text(encoding="utf-8"))
            if previous["ids"] == ids:
                return previous["songs"]
        except (ValueError, KeyError):
            pass
    seeds = random.sample(ids, min(len(ids), 3))
    rows = metadata("discovery", ",".join(seeds))
    base = [s for s in rows if s["id"] in seeds and not s["seed"]]
    known = {(s["title"].casefold(), s["artist"].casefold()) for s in songs}
    ranked = []
    for s in rows:
        key = s["title"].casefold(), s["artist"].casefold()
        if not s["seed"] or s["id"] in ids or key in known:
            continue
        known.add(key)
        ranked.append([max((score(b, s) for b in base), default=0), s])
    ranked.sort(key=lambda pair: -pair[0])
    shapes = [v for b in base if (v := shape(b["wave"]))]
    if shapes:
        for pair in ranked[:8]:
            v = shape(pair[1]["wave"])
            if v:
                pair[0] += max(0, 2-3*min(sum(abs(x-y) for x,y in zip(v,w)) for w in shapes))
    results, artists, seen = [], {}, set()
    for _, song in sorted(ranked, key=lambda pair: -pair[0]):
        artist = song["artist"].casefold()
        if artists.get(artist, 0) < 2 and song["id"] not in seen:
            results.append(song)
            seen.add(song["id"])
            artists[artist] = artists.get(artist, 0)+1
    if results:
        save(path, dict(ids=ids, songs=results[:16]))
    return results[:16]
