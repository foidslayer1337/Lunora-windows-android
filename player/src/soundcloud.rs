//! The public SoundCloud catalogue, read directly instead of through an external resolver.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use regex_lite::Regex;
use serde_json::Value;

use crate::language::tr;
use crate::library::{Song, escape};
use crate::net::{self, Error};
use crate::stream::Hls;

const API: &str = "https://api-v2.soundcloud.com";

pub fn is_track_id(id: &str) -> bool {
    (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The same picture in another size. Other addresses stay as they are.
pub fn cover_url(url: &str, size: &str) -> String {
    let known = url.strip_prefix("https://").and_then(|u| u.split('/').next()).is_some_and(|host| host.ends_with(".sndcdn.com"));
    let end = url.find('?').unwrap_or(url.len());
    let (path, rest) = url.split_at(end);
    let Some((name, kind)) = path.rsplit_once('.').filter(|_| known) else { return url.to_owned() };
    let Some((base, old)) = name.rsplit_once('-') else { return url.to_owned() };
    let sized = old.strip_prefix('t').is_some_and(|s| s.split('x').count() == 2 && s.bytes().all(|b| b.is_ascii_digit() || b == b'x'));
    if matches!(kind, "jpg" | "jpeg" | "png") && (sized || matches!(old, "original" | "large" | "crop")) {
        format!("{base}-{size}.jpg{rest}")
    } else {
        url.to_owned()
    }
}

#[derive(Clone)]
pub struct Stream {
    pub hls: Arc<Hls>,
    pub label: String,
}

pub struct SoundCloud {
    client: Mutex<String>,
    streams: Mutex<HashMap<String, (Stream, Instant)>>,
    cache: std::path::PathBuf,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|n| n.is_finite()).unwrap_or_default()
}

/// Words, with "quoted groups" kept together.
fn split_tags(list: &str) -> Vec<String> {
    let mut tags = vec![];
    for (i, part) in list.split('"').enumerate() {
        if i % 2 == 1 { tags.push(part.to_owned()) } else { tags.extend(part.split_whitespace().map(str::to_owned)) }
    }
    tags.retain(|t| !t.is_empty());
    tags.truncate(18);
    tags
}

fn track(row: &Value, seed: &str) -> Option<Song> {
    let id = row.get("id")?.as_u64()?.to_string();
    let name = text(row, "title");
    if name.is_empty() || !is_track_id(&id) {
        return None;
    }
    let user = &row["user"];
    let publisher = &row["publisher_metadata"];
    let artist = [text(publisher, "artist"), text(user, "username")].into_iter().find(|a| !a.is_empty()).unwrap_or("SoundCloud");
    let bpm = [&row["bpm"], &publisher["bpm"]].into_iter().map(number).find(|b| (35. ..=300.).contains(b)).unwrap_or_default();
    let artwork = [text(row, "artwork_url"), text(user, "avatar_url")]
        .into_iter()
        .find(|a| a.starts_with("https://") && !a.contains("default_avatar"))
        .unwrap_or_default();
    Some(Song {
        id,
        name: name.to_owned(),
        artist: artist.to_owned(),
        image: cover_url(artwork, "t300x300"),
        genre: text(row, "genre").to_owned(),
        tags: split_tags(text(row, "tag_list")),
        bpm,
        waveform: text(row, "waveform_url").to_owned(),
        duration_ms: number(&row["duration"]) as i64,
        seed: seed.to_owned(),
        ..Default::default()
    })
}

fn playable(row: &Value) -> bool {
    text(row, "policy") != "BLOCK" && row.get("streamable") != Some(&Value::Bool(false))
}

fn rows(page: &Value) -> &[Value] {
    page.as_array().or_else(|| page.get("collection")?.as_array()).map_or(&[], |a| a)
}

/// Formats Lunora can play, best first. Protected ones are left out.
fn formats(track: &Value, saver: bool) -> Vec<(&str, u32, bool)> {
    let mut list: Vec<_> = track["media"]["transcodings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| text(&t["format"], "protocol") == "hls")
        .filter_map(|t| {
            let (preset, mime) = (text(t, "preset"), text(&t["format"], "mime_type"));
            let adaptive = preset.starts_with("abr");
            if !(mime.contains("mp4a.40.2") || mime == "audio/mpeg" || adaptive) {
                return None;
            }
            let rate = match preset {
                p if p.contains("256") => 256,
                p if p.contains("160") => 160,
                p if p.contains("96") => 96,
                _ => 128,
            };
            Some((text(t, "url"), rate, t.get("snipped") == Some(&Value::Bool(true))))
        })
        .filter(|t| t.0.starts_with("https://"))
        .collect();
    list.sort_by_key(|&(_, rate, preview)| (preview, if saver { (rate as i32 - 96).abs() } else { -(rate as i32) }));
    list
}

impl SoundCloud {
    pub fn new(folder: &std::path::Path) -> Self {
        let cache = folder.join("soundcloud-client");
        let client = std::fs::read_to_string(&cache).unwrap_or_default().trim().to_owned();
        SoundCloud { client: Mutex::new(client), streams: Default::default(), cache }
    }

    /// The public key the website itself uses. It changes from time to time.
    fn renew(&self, old: &str) -> Result<String, String> {
        // One lookup at a time. Whoever waited takes the fresh key.
        let mut client = self.client.lock().unwrap();
        if *client != old && !client.is_empty() {
            return Ok(client.clone());
        }
        let home = net::page("https://soundcloud.com/", 4_000_000)?;
        let scripts = Regex::new(r#"<script[^>]+src="(https://a-v2\.sndcdn\.com/assets/[^"]+\.js)""#).unwrap();
        let key = Regex::new(r#"client_id\s*[:=]\s*"([0-9a-zA-Z]{32})""#).unwrap();
        let addresses: Vec<_> = scripts.captures_iter(&home).map(|c| c.get(1).unwrap().as_str()).collect();
        for address in addresses.into_iter().rev() {
            let Ok(script) = net::text(address, 12_000_000) else { continue };
            if let Some(found) = key.captures(&script) {
                *client = found[1].to_owned();
                let _ = std::fs::write(&self.cache, client.as_str());
                return Ok(client.clone());
            }
        }
        Err(tr("SoundCloud zmienił dostęp do katalogu. Potrzebna jest nowa wersja Lunory.", "SoundCloud changed access to its catalog. A new version of Lunora is needed.").into())
    }

    fn call(&self, address: &str) -> Result<Value, String> {
        let mut client = self.client.lock().unwrap().clone();
        for attempt in 0..3 {
            if client.is_empty() {
                client = self.renew("")?;
            }
            let separator = if address.contains('?') { '&' } else { '?' };
            match net::json(&format!("{address}{separator}client_id={client}")) {
                Err(Error::Status(401 | 403)) if attempt == 0 => client = self.renew(&client)?,
                Err(Error::Offline | Error::Status(429 | 500..)) if attempt < 2 => std::thread::sleep(Duration::from_millis(400 << attempt)),
                Err(Error::Status(404)) => return Err(tr("SoundCloud nie udostępnia już tego nagrania.", "SoundCloud no longer offers this recording.").into()),
                other => return Ok(other?),
            }
        }
        Err(tr("SoundCloud nie udostępnił wyniku. Spróbuj ponownie.", "SoundCloud did not return a result. Try again.").into())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Song>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(vec![]);
        }
        let link = Regex::new(r"^https://(?:www\.|m\.)?soundcloud\.com/[\w-]+/[\w-]+/?(?:\?.*)?$").unwrap();
        if link.is_match(query) {
            let row = self.call(&format!("{API}/resolve?url={}", escape(query)))?;
            return Ok(track(&row, "").into_iter().collect());
        }
        let page = self.call(&format!("{API}/search/tracks?q={}&limit={limit}", escape(query)))?;
        Ok(rows(&page).iter().filter(|r| playable(r)).filter_map(|r| track(r, "")).collect())
    }

    pub fn tracks(&self, ids: &[&str]) -> Result<Vec<Song>, String> {
        let ids: Vec<_> = ids.iter().copied().filter(|id| is_track_id(id)).collect();
        let mut found = vec![];
        for part in ids.chunks(40) {
            let page = self.call(&format!("{API}/tracks?ids={}", part.join("%2C")))?;
            found.extend(rows(&page).iter().filter_map(|r| track(r, "")));
        }
        Ok(found)
    }

    pub fn related(&self, id: &str) -> Result<Vec<Song>, String> {
        let page = self.call(&format!("{API}/tracks/{id}/related?limit=16"))?;
        Ok(rows(&page).iter().filter(|r| playable(r)).filter_map(|r| track(r, id)).collect())
    }

    /// Title and track numbers of a public set.
    pub fn set(&self, url: &str) -> Result<(String, Vec<(String, String)>), String> {
        let page = self.call(&format!("{API}/resolve?url={}", escape(url)))?;
        let rows = page["tracks"].as_array().into_iter().flatten();
        let list = rows.filter_map(|r| Some((r.get("id")?.as_u64()?.to_string(), text(r, "title").to_owned()))).collect();
        Ok((text(&page, "title").to_owned(), list))
    }

    pub fn stream(&self, id: &str, saver: bool) -> Result<Stream, String> {
        if !is_track_id(id) {
            return Err(tr("Błędny identyfikator nagrania.", "Invalid recording ID.").into());
        }
        let key = format!("{id}{saver}");
        if let Some((stream, until)) = self.streams.lock().unwrap().get(&key)
            && *until > Instant::now()
        {
            return Ok(stream.clone());
        }
        let info = self.call(&format!("{API}/tracks/{id}"))?;
        let pass = text(&info, "track_authorization");
        let mut problem = tr("SoundCloud nie udostępnia tego nagrania do odtwarzania.", "SoundCloud does not offer this recording for playback.").to_owned();
        for (address, rate, preview) in formats(&info, saver) {
            let found = self.call(&format!("{address}?track_authorization={pass}")).and_then(|reply| Ok(Hls::load(text(&reply, "url"), saver)?));
            match found {
                Ok(hls) => {
                    let label = format!("SoundCloud · {} · {rate} kb/s{}", hls.codec, if preview { tr(" · fragment", " · preview") } else { "" });
                    let stream = Stream { hls: Arc::new(hls), label };
                    let mut streams = self.streams.lock().unwrap();
                    streams.retain(|_, (_, until)| *until > Instant::now());
                    streams.insert(key, (stream.clone(), Instant::now() + Duration::from_secs(240)));
                    return Ok(stream);
                }
                Err(e) => problem = e,
            }
        }
        Err(problem)
    }

    /// Forget an address that stopped working.
    pub fn forget(&self, id: &str) {
        self.streams.lock().unwrap().retain(|key, _| !key.starts_with(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn covers_change_size_only_on_soundcloud() {
        let art = "https://i1.sndcdn.com/artworks-abc-def-0-large.jpg";
        assert_eq!(cover_url(art, "t300x300"), "https://i1.sndcdn.com/artworks-abc-def-0-t300x300.jpg");
        assert_eq!(cover_url("https://i1.sndcdn.com/artworks-a-t120x120.png", "large"), "https://i1.sndcdn.com/artworks-a-large.jpg");
        assert_eq!(cover_url("https://i1.sndcdn.com/artworks-a-b.jpg", "large"), "https://i1.sndcdn.com/artworks-a-b.jpg");
        assert_eq!(cover_url("C:\\x-large.jpg", "t300x300"), "C:\\x-large.jpg");
    }

    #[test]
    fn tracks_are_read() {
        let row = json!({"id": 77, "title": "T", "user": {"username": "U"}, "publisher_metadata": {"artist": "A"}, "duration": 128062,
            "artwork_url": null, "tag_list": "phonk \"drift phonk\" x", "bpm": null, "genre": "Phonk"});
        let song = track(&row, "5").unwrap();
        assert_eq!((song.artist.as_str(), song.duration_ms, song.seed.as_str()), ("A", 128062, "5"));
        assert_eq!(song.tags, ["phonk", "drift phonk", "x"]);
        assert!(track(&json!({"id": 1}), "").is_none());
    }

    #[test]
    fn formats_are_ranked() {
        let t = |preset: &str, mime: &str, protocol: &str| json!({"preset": preset, "url": format!("https://x/{preset}"), "snipped": false, "format": {"protocol": protocol, "mime_type": mime}});
        let info = json!({"media": {"transcodings": [t("aac_96k", "audio/mp4; codecs=\"mp4a.40.2\"", "hls"), t("abr_sq", "audio/mpegurl", "hls"),
            t("aac_160k", "audio/mp4; codecs=\"mp4a.40.2\"", "hls"), t("aac_256k", "audio/mp4; codecs=\"mp4a.40.2\"", "cbc-encrypted-hls")]}});
        assert_eq!(formats(&info, false)[0].1, 160);
        assert_eq!(formats(&info, true)[0].1, 96);
        assert_eq!(formats(&info, false).len(), 3);
    }
}
