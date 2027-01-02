//! Public playlists from other services, and matching their songs with SoundCloud.
use std::collections::HashMap;

use regex_lite::{Regex, RegexBuilder};
use serde_json::{Value, json};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::library::{Missing, Song};
use crate::net;
use crate::soundcloud::{SoundCloud, is_track_id};

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("pattern")
}

fn capture(pattern: &str, text: &str) -> Option<String> {
    re(pattern).captures(text).map(|c| c[1].to_owned())
}

/// Recognise a link and turn it into the key kept in the library. Spotify keys stay bare, as in every older version.
pub fn playlist_key(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 2048 {
        return None;
    }
    let spotify = r"^(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?(?:embed/)?playlist/|spotify:playlist:)([A-Za-z0-9]{22})/?(?:[?#].*)?$";
    if let Some(key) = capture(spotify, text) {
        return Some(key);
    }
    let rest = text.strip_prefix("https://")?;
    let (host, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = path.trim_end_matches('/');
    match host {
        "music.youtube.com" | "www.youtube.com" | "youtube.com" | "m.youtube.com" | "youtu.be" => {
            let page = if host == "youtu.be" { re(r"^/[\w-]{11}$").is_match(path) } else { matches!(path, "/playlist" | "/watch") };
            let list = capture(r"(?:^|&)list=([A-Za-z0-9_-]{10,128})(?:&|$)", query)?;
            page.then(|| format!("yt:{list}"))
        }
        "music.apple.com" => {
            re(r"^/[a-zA-Z]{2}/playlist/(?:[A-Za-z0-9%._~-]+/)?pl\.[A-Za-z0-9_-]{5,128}$").is_match(path).then(|| format!("am:{path}"))
        }
        "www.soundcloud.com" | "m.soundcloud.com" | "soundcloud.com" => re(r"^/[\w-]+/sets/[\w-]+$").is_match(path).then(|| format!("sc:{path}")),
        "on.soundcloud.com" => re(r"^/[a-zA-Z0-9_-]{4,80}$").is_match(path).then(|| format!("short:{path}")),
        _ => None,
    }
}

pub fn provider(key: &str) -> &'static str {
    match key.split_once(':').map(|k| k.0) {
        _ if key.is_empty() => "",
        Some("am") => "Apple Music",
        Some("yt") => "YouTube Music",
        Some("sc" | "short") => "SoundCloud",
        _ => "Spotify",
    }
}

/// The part of a key that stays the same when a playlist is renamed.
pub fn identity(key: &str) -> &str {
    if key.starts_with("am:") { key.rsplit('/').next().unwrap_or(key) } else { key }
}

/// A page about a song that was not found.
pub fn original(id: &str) -> Option<String> {
    let (kind, rest) = id.split_once(':').unwrap_or(("", id));
    match kind {
        "" if re("^[A-Za-z0-9]{22}$").is_match(rest) => Some(format!("https://open.spotify.com/track/{rest}")),
        "yt" if re("^[A-Za-z0-9_-]{11}$").is_match(rest) => Some(format!("https://music.youtube.com/watch?v={rest}")),
        "am" => {
            let parts = re("^([a-zA-Z]{2})/([0-9]{1,20})$").captures(rest)?;
            Some(format!("https://music.apple.com/{}/song/{}", &parts[1], &parts[2]))
        }
        _ => None,
    }
}

#[derive(Default)]
struct Rows {
    list: Vec<Missing>,
    seen: HashMap<String, usize>,
}

impl Rows {
    fn add(&mut self, id: String, name: &str, artist: &str) {
        let n = self.seen.entry(id.clone()).or_default();
        let position = Some(self.list.len() as i64);
        self.list.push(Missing { key: format!("{id}#{n}"), name: name.trim().into(), artist: artist.trim().into(), id, position });
        *n += 1;
    }
}

type List = (String, Vec<Missing>);

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn script(html: &str, id: &str) -> Option<Value> {
    let start = html.find(&format!("id=\"{id}\"")).or_else(|| html.find(&format!("id='{id}'")))?;
    let body = &html[start + html[start..].find('>')? + 1..];
    serde_json::from_str(&body[..body.find("</script>")?]).ok()
}

pub fn read(key: &str, cloud: &SoundCloud) -> Result<List, String> {
    let name = provider(key);
    let list = match key.split_once(':') {
        Some(("am", path)) => apple(&net::page(&format!("https://music.apple.com{path}"), 12_000_000)?, path.get(1..3).unwrap_or("us")),
        Some(("yt", list)) => youtube(list)?,
        Some((kind, path)) => {
            let url = if kind == "short" { net::follow(&format!("https://on.soundcloud.com{path}"))? } else { format!("https://soundcloud.com{path}") };
            let (title, tracks) = cloud.set(url.split('?').next().unwrap_or(&url))?;
            let mut rows = Rows::default();
            for (id, name) in tracks.into_iter().filter(|t| is_track_id(&t.0)) {
                let name = if name.is_empty() { trf!("Nagranie {id}", "Recording {id}") } else { name };
                rows.add(format!("sc:{id}"), &name, "SoundCloud");
            }
            Some((title, rows.list))
        }
        None => spotify(&net::page(&format!("https://open.spotify.com/embed/playlist/{key}"), 12_000_000)?),
    };
    match list {
        Some((title, rows)) if !rows.is_empty() => Ok((if title.is_empty() { name.to_owned() } else { title }, rows)),
        _ => Err(trf!("{name} nie zwrócił publicznej playlisty. Sprawdź link i dostęp do niej.", "{name} did not return a public playlist. Check the link and who can see it.")),
    }
}

/// A search for the title behind a Spotify track link. Other text is left alone.
pub fn spotify_track(query: &str) -> Result<Option<String>, String> {
    let link = r"^(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?track/|spotify:track:)([a-zA-Z0-9]{22})(?:[?#].*)?$";
    let Some(id) = capture(link, query.trim()) else { return Ok(None) };
    let info = net::json(&format!("https://open.spotify.com/oembed?url=https://open.spotify.com/track/{id}"))?;
    Ok(Some(text(&info, "title").to_owned()))
}

fn spotify(html: &str) -> Option<List> {
    let data = script(html, "__NEXT_DATA__")?;
    let entity = data.pointer("/props/pageProps/state/data/entity")?;
    let mut rows = Rows::default();
    for t in entity["trackList"].as_array()? {
        if let Some(id) = text(t, "uri").strip_prefix("spotify:track:").filter(|id| id.len() == 22) {
            rows.add(id.to_owned(), text(t, "title"), text(t, "subtitle"));
        }
    }
    Some((text(entity, "title").to_owned(), rows.list))
}

fn apple(html: &str, region: &str) -> Option<List> {
    let data = script(html, "serialized-server-data")?;
    let pages = data.as_array().or_else(|| data.get("data")?.as_array())?;
    let mut title = "Apple Music".to_owned();
    let mut rows = Rows::default();
    let sections = pages.iter().filter_map(|p| p.pointer("/data/sections")?.as_array()).flatten();
    for section in sections {
        let kind = text(section, "itemKind");
        for item in section["items"].as_array().into_iter().flatten() {
            let name = text(item, "title");
            if name.is_empty() {
                continue;
            }
            if kind == "containerDetailHeaderLockup" {
                title = name.to_owned();
            }
            let id = item.pointer("/contentDescriptor/identifiers/storeAdamID").map(|v| v.as_str().map_or(v.to_string(), str::to_owned));
            let Some(id) = id.filter(|id| kind == "trackLockup" && !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())) else {
                continue;
            };
            let links = item["subtitleLinks"].as_array().into_iter().flatten().map(|l| text(l, "title")).collect::<Vec<_>>().join(", ");
            let artist = Some(text(item, "artistName")).filter(|a| !a.is_empty()).unwrap_or(&links);
            rows.add(format!("am:{region}/{id}"), name, artist);
        }
    }
    Some((title, rows.list))
}

fn youtube(list: &str) -> Result<Option<List>, String> {
    let html = net::page(&format!("https://www.youtube.com/playlist?list={list}&hl=en"), 12_000_000)?;
    let Some(start) = html.find("ytInitialData = ") else { return Ok(None) };
    let mut stream = serde_json::Deserializer::from_str(&html[start + 16..]).into_iter::<Value>();
    let Some(Ok(data)) = stream.next() else { return Ok(None) };
    let title = ["/metadata/playlistMetadataRenderer/title", "/microformat/microformatDataRenderer/title"]
        .iter()
        .find_map(|p| data.pointer(p)?.as_str())
        .unwrap_or("YouTube Music")
        .to_owned();
    let mut rows = Rows::default();
    let mut more = videos(&data, &mut rows);
    let version = capture(r#""INNERTUBE_CLIENT_VERSION":"([^"]+)""#, &html).unwrap_or_else(|| "2.20261201.00.00".into());
    // A page holds a hundred videos. Fifty pages are more than YouTube allows in a playlist.
    for _ in 0..50 {
        let Some(token) = more.take() else { break };
        let ask = json!({"context": {"client": {"clientName": "WEB", "clientVersion": version, "hl": "en"}}, "continuation": token});
        let Ok(page) = net::post("https://www.youtube.com/youtubei/v1/browse?prettyPrint=false", &ask) else { break };
        let before = rows.list.len();
        more = videos(&page, &mut rows).filter(|_| rows.list.len() > before);
    }
    Ok(Some((title, rows.list)))
}

/// Collect videos wherever the page keeps them and return the address of the next page.
fn videos(node: &Value, rows: &mut Rows) -> Option<String> {
    match node {
        Value::Object(map) => {
            if let Some(v) = map.get("playlistVideoRenderer") {
                let name = v.pointer("/title/runs/0/text").or_else(|| v.pointer("/title/simpleText")).and_then(Value::as_str);
                let by = v.pointer("/shortBylineText/runs/0/text").and_then(Value::as_str);
                video(rows, text(v, "videoId"), name.unwrap_or_default(), by.unwrap_or_default());
                return None;
            }
            if let Some(v) = map.get("lockupViewModel").filter(|v| text(v, "contentType") == "LOCKUP_CONTENT_TYPE_VIDEO") {
                let info = &v["metadata"]["lockupMetadataViewModel"];
                let by = info.pointer("/metadata/contentMetadataViewModel/metadataRows/0/metadataParts/0/text/content").and_then(Value::as_str);
                video(rows, text(v, "contentId"), text(&info["title"], "content"), by.unwrap_or_default());
                return None;
            }
            if let Some(token) = map.get("continuationItemRenderer").and_then(|c| find_token(c)) {
                return Some(token);
            }
            map.values().fold(None, |found, v| videos(v, rows).or(found))
        }
        Value::Array(items) => items.iter().fold(None, |found, v| videos(v, rows).or(found)),
        _ => None,
    }
}

fn find_token(node: &Value) -> Option<String> {
    match node {
        Value::Object(map) => map.get("continuationCommand").and_then(|c| Some(c.get("token")?.as_str()?.to_owned())).or_else(|| map.values().find_map(find_token)),
        Value::Array(items) => items.iter().find_map(find_token),
        _ => None,
    }
}

fn video(rows: &mut Rows, id: &str, title: &str, by: &str) {
    if id.len() != 11 || matches!(title, "" | "[Deleted video]" | "[Private video]") {
        return;
    }
    let ignoring_case = |pattern: &str| RegexBuilder::new(pattern).case_insensitive(true).build().expect("pattern");
    let by = ignoring_case(r"(?: - Topic|VEVO)$").replace(by, "").into_owned();
    let noise = r"\s*[\[(](?:official\s+)?(?:music\s+video|audio|video|lyric video|lyrics|visualizer|hd|4k)[\])]\s*$";
    let title = ignoring_case(noise).replace(title, "").into_owned();
    match re(r"\s+[-–—]\s+").splitn(&title, 2).collect::<Vec<_>>()[..] {
        [artist, name] => rows.add(format!("yt:{id}"), name, artist),
        _ => rows.add(format!("yt:{id}"), &title, &by),
    }
}

/// Lower case words without accents.
pub fn words(text: &str) -> Vec<String> {
    let plain: String = text.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).map(|c| if c == 'ł' { 'l' } else { c }).collect();
    plain.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

const VERSIONS: [&str; 8] = ["remix", "cover", "slowed", "sped", "instrumental", "nightcore", "live", "edit"];

/// The candidate that is the same song, not a remix or a cover of it.
pub fn best_match<'a>(name: &str, artist: &str, candidates: &'a [Song]) -> Option<&'a Song> {
    let title = words(name);
    let artist = words(artist.split([',', ';', '·']).next().unwrap_or_default());
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let mut best: Option<(f64, &Song)> = None;
    for song in candidates {
        let (found, by) = (words(&song.name), words(&song.artist));
        let same = title.iter().all(|w| found.contains(w))
            && artist.iter().all(|w| found.contains(w) || by.contains(w))
            && VERSIONS.iter().all(|v| title.iter().any(|w| w == v) == found.iter().any(|w| w == v));
        let score = title.len() as f64 / found.len().max(1) as f64 + if artist == by { 1. } else { 0. };
        if same && best.is_none_or(|b| score > b.0) {
            best = Some((score, song));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_recognised() {
        for (link, key) in [
            ("https://open.spotify.com/intl-pl/playlist/37i9dQZF1DXcBWIGoYBM5M?si=1", Some("37i9dQZF1DXcBWIGoYBM5M")),
            ("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M", Some("37i9dQZF1DXcBWIGoYBM5M")),
            ("https://music.youtube.com/playlist?list=PLabcdefghij&x=1", Some("yt:PLabcdefghij")),
            ("https://youtu.be/abcdefghijk?list=PLabcdefghij", Some("yt:PLabcdefghij")),
            ("https://music.apple.com/pl/playlist/x-y/pl.u-abcde12?l=pl", Some("am:/pl/playlist/x-y/pl.u-abcde12")),
            ("https://soundcloud.com/a-b/sets/c_d?si=2", Some("sc:/a-b/sets/c_d")),
            ("https://on.soundcloud.com/AbCdE12", Some("short:/AbCdE12")),
            ("http://soundcloud.com/a/sets/b", None),
            ("https://evil@soundcloud.com/a/sets/b", None),
            ("https://soundcloud.com/a/b", None),
            ("metallica", None),
        ] {
            assert_eq!(playlist_key(link).as_deref(), key, "{link}");
        }
        assert_eq!((provider("37i9"), provider("am:/x"), provider("")), ("Spotify", "Apple Music", ""));
        assert_eq!(original("am:pl/12").unwrap(), "https://music.apple.com/pl/song/12");
    }

    #[test]
    fn pages_are_read() {
        let spotify_page = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"title":"Hity","trackList":[
            {"uri":"spotify:track:0123456789012345678901","title":"A","subtitle":"B"},{"uri":"spotify:episode:1","title":"C"},{"uri":"spotify:track:0123456789012345678901","title":"A","subtitle":"B"}]}}}}}}</script>"#;
        let (name, rows) = spotify(spotify_page).unwrap();
        assert_eq!((name.as_str(), rows.len(), rows[1].key.as_str()), ("Hity", 2, "0123456789012345678901#1"));
        let apple_page = r#"<script type="application/json" id="serialized-server-data">[{"data":{"sections":[{"itemKind":"containerDetailHeaderLockup","items":[{"title":"Moja"}]},
            {"itemKind":"trackLockup","items":[{"title":"T","subtitleLinks":[{"title":"X"},{"title":"Y"}],"contentDescriptor":{"identifiers":{"storeAdamID":"123"}}}]}]}}]</script>"#;
        let (name, rows) = apple(apple_page, "pl").unwrap();
        assert_eq!((name.as_str(), rows[0].artist.as_str(), rows[0].id.as_str()), ("Moja", "X, Y", "am:pl/123"));
        let page = json!({"a": [{"playlistVideoRenderer": {"videoId": "abcdefghijk", "title": {"runs": [{"text": "Artist - Song (Official Video)"}]}, "shortBylineText": {"runs": [{"text": "ArtistVEVO"}]}}},
            {"playlistVideoRenderer": {"videoId": "abcdefghijl", "title": {"runs": [{"text": "Solo"}]}, "shortBylineText": {"runs": [{"text": "Band - Topic"}]}}},
            {"continuationItemRenderer": {"x": {"continuationCommand": {"token": "NEXT"}}}}]});
        let mut rows = Rows::default();
        assert_eq!(videos(&page, &mut rows).as_deref(), Some("NEXT"));
        assert_eq!((rows.list[0].name.as_str(), rows.list[0].artist.as_str()), ("Song", "Artist"));
        assert_eq!((rows.list[1].name.as_str(), rows.list[1].artist.as_str()), ("Solo", "Band"));
    }

    #[test]
    fn matching_ignores_accents_but_not_versions() {
        let song = |name: &str, artist: &str| Song { name: name.into(), artist: artist.into(), ..Default::default() };
        let list = [song("Zażółć gęślą (slowed)", "Ktoś"), song("KTOS - ZAZOLC GESLA", "uploader"), song("Zażółć gęślą", "Ktoś")];
        assert_eq!(best_match("Zażółć gęślą", "Ktoś, Inny", &list).unwrap(), &list[2]);
        assert_eq!(best_match("Zazolc gesla slowed", "Ktos", &list).unwrap(), &list[0]);
        assert!(best_match("Inne", "Ktoś", &list).is_none());
    }
}
