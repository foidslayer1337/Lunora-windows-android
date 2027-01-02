//! "Dla Ciebie": songs close to the saved ones, chosen on this computer.
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::import::{best_match, words};
use crate::language::english;
use crate::library::{Song, write_safely};
use crate::local::{self, NOBODY, hex};
use crate::net;
use crate::soundcloud::{SoundCloud, is_track_id};

const COUNT: usize = 12;
/// How a note about one song starts in the saved file. The window shows it in its own language.
const SIMILAR: &str = "Podobne do ";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Feed {
    profile: String,
    /// Seconds since 1970. Files of version 2 hold a date here and are simply made anew.
    created: u64,
    pub turn: i64,
    pub note: String,
    pub songs: Vec<Song>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Feed {
    pub fn old(&self) -> bool {
        now().saturating_sub(self.created) > 24 * 3600
    }
}

/// The note in the language of the window.
pub fn note(saved: &str) -> String {
    match saved.strip_prefix(SIMILAR) {
        Some(song) if english() => format!("Similar to {}", song.replace('„', "“")),
        _ => saved.to_owned(),
    }
}

pub fn profile(saved: &[Song]) -> String {
    let mut keys: Vec<_> = saved.iter().map(|s| s.key()).collect();
    keys.sort_unstable();
    hex(keys.join("\n").as_bytes())
}

pub fn read(folder: &Path, profile: &str) -> Option<Feed> {
    let feed: Feed = serde_json::from_slice(&std::fs::read(folder.join("discovery.json")).ok()?).ok()?;
    let good = feed.profile == profile && (1..=COUNT).contains(&feed.songs.len()) && feed.songs.iter().all(|s| !s.is_local() && is_track_id(&s.id));
    good.then_some(feed)
}

fn clean(text: &str) -> String {
    words(text).join(" ")
}

fn style(text: &str) -> String {
    let plain = clean(text);
    match plain.as_str() {
        "hip hop" | "hip hop rap" | "hiphop rap" | "rap hip hop" => "hiphop".into(),
        "r b" | "rnb soul" | "rhythm and blues" => "rnb".into(),
        "drum bass" | "drum and bass" | "drum n bass" | "d n b" => "dnb".into(),
        "lo fi" => "lofi".into(),
        "music" | "original" | "original mix" | "free download" | "remix" | "audio" | "various" | "official" | "track" | "soundcloud" | "single" | "new" => String::new(),
        _ => plain,
    }
}

fn labels(song: &Song) -> impl Iterator<Item = &String> {
    std::iter::once(&song.genre).chain(&song.tags)
}

fn style_query(song: &Song) -> &str {
    labels(song).find(|l| !style(l).is_empty()).map_or("", String::as_str)
}

type Tags = HashMap<String, f64>;

fn tags(song: &Song) -> Tags {
    let mut result = Tags::new();
    let mut add = |tag: &str, weight: f64| {
        if !tag.is_empty() {
            let old = result.entry(tag.to_owned()).or_insert(0.);
            *old = old.max(weight);
        }
    };
    for label in labels(song) {
        let tag = style(label);
        let weight = if *label == song.genre { 1. } else { 0.65 };
        add(&tag, weight);
        let wider = match tag.as_str() {
            "trap" | "drill" | "gangsta rap" | "boom bap" | "rap" => "hiphop",
            "deep house" | "tech house" | "progressive house" | "electro house" => "house",
            "indie rock" | "alternative rock" => "rock",
            "liquid dnb" => "dnb",
            "black metal" | "death metal" => "metal",
            "pop punk" => "punk",
            _ => "",
        };
        add(wider, weight * 0.6);
    }
    result
}

fn similarity(source: &Song, of_source: &Tags, song: &Song, of_song: &Tags) -> f64 {
    let (mut shared, mut strongest) = (0., 0f64);
    for (tag, weight) in of_song {
        let overlap = weight.min(of_source.get(tag).copied().unwrap_or_default());
        shared += overlap;
        strongest = strongest.max(overlap);
    }
    let mut score = 5.5 * (0.72 * strongest + 0.28 * f64::min(1., shared / 1.65));
    if !source.id.is_empty() && song.seed == source.id {
        score += 1.65;
    }
    if source.bpm >= 35. && song.bpm >= 35. {
        // Double and half tempo feel the same.
        let distance = (source.bpm / song.bpm).log2().abs();
        score += 1.3 * (1. - distance.min((1. - distance).abs()) / 0.21).max(0.);
    }
    if let (Some(a), Some(b)) = (source.shape, song.shape) {
        let gap = (a[0] - b[0]).abs() + 0.8 * (a[1] - b[1]).abs() + 1.2 * (a[2] - b[2]).abs();
        score += 1.7 * (1. - gap / 0.7).max(0.);
    }
    score
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn rank(saved: &[Song], seeds: &[Song], candidates: &[Song], turn: i64) -> Vec<Song> {
    let owned = || saved.iter().chain(seeds);
    let known: HashSet<&str> = owned().map(|s| s.key()).collect();
    let recording = |s: &Song| format!("{}|{}", clean(&s.artist), clean(&s.name));
    let recordings: HashSet<String> = owned().map(recording).collect();
    let unnamed: HashSet<String> = saved.iter().filter(|s| s.artist.is_empty() || s.artist == NOBODY).map(|s| clean(&s.name)).collect();
    let mut taste = Tags::new();
    for (tag, weight) in saved.iter().flat_map(tags) {
        *taste.entry(tag).or_default() += weight;
    }
    let top = taste.values().copied().fold(1., f64::max);
    let reference: Vec<_> = seeds.iter().map(|s| (s, tags(s))).collect();
    let mut dice = Dice(turn as u64);
    let mut pool: Vec<(&Song, String, String, f64)> = vec![];
    for song in candidates {
        let key = recording(song);
        if known.contains(song.key()) || recordings.contains(&key) || unnamed.contains(&clean(&song.name)) {
            continue;
        }
        let own = tags(song);
        let liked = own.iter().map(|(t, w)| taste.get(t).copied().unwrap_or_default() * w / top).fold(0., f64::max);
        let close = reference.iter().map(|(s, t)| similarity(s, t, song, &own)).fold(0., f64::max);
        pool.push((song, clean(&song.artist), key, close + 0.9 * liked + dice.roll() * 0.24));
    }
    let mut result: Vec<Song> = vec![];
    let mut artists: HashMap<String, f64> = HashMap::new();
    while result.len() < COUNT && !pool.is_empty() {
        let worth = |p: &(&Song, String, String, f64)| p.3 - artists.get(&p.1).copied().unwrap_or_default() * 1.35;
        let best = (0..pool.len()).max_by(|a, b| worth(&pool[*a]).total_cmp(&worth(&pool[*b]))).unwrap_or(0);
        let (song, artist, key, _) = pool.swap_remove(best);
        result.push(song.clone());
        if !artist.is_empty() {
            *artists.entry(artist).or_default() += 1.;
        }
        pool.retain(|p| p.0.id != song.id && p.2 != key);
    }
    result
}

/// Loudness, share of quiet parts and liveliness of a waveform.
fn describe(samples: &[f64]) -> Option<[f64; 3]> {
    if !(12..=4096).contains(&samples.len()) || samples.iter().any(|x| !(0. ..=65535.).contains(x)) {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let peak = sorted[(samples.len() - 1) * 95 / 100];
    if peak == 0. {
        return None;
    }
    let levels: Vec<f64> = samples.iter().map(|s| (s / peak).min(1.)).collect();
    let n = levels.len() as f64;
    let quiet = levels.iter().filter(|l| **l < 0.4).count() as f64;
    let change: f64 = levels.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
    Some([levels.iter().sum::<f64>() / n, quiet / n, change / (n - 1.)])
}

fn load_shape(song: &mut Song) {
    let name = song.waveform.strip_prefix("https://wave.sndcdn.com/").and_then(|n| n.strip_suffix(".json"));
    if !name.is_some_and(|n| n.len() < 180 && !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
        return;
    }
    let Ok(wave) = net::json(&song.waveform) else { return };
    let samples: Vec<f64> = wave["samples"].as_array().into_iter().flatten().map(|v| v.as_f64().unwrap_or(-1.)).collect();
    song.shape = describe(&samples);
}

fn seeds(saved: &[Song], turn: i64) -> Vec<Song> {
    let mut groups: Vec<(String, Vec<&Song>)> = vec![];
    for song in saved {
        let kind = Some(style(style_query(song))).filter(|s| !s.is_empty()).unwrap_or_else(|| clean(&song.artist));
        match groups.iter_mut().find(|g| g.0 == kind) {
            Some(group) => group.1.push(song),
            None => groups.push((kind, vec![song])),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
    let turn = turn.unsigned_abs() as usize;
    let mut choices = vec![];
    for round in 0..saved.len() {
        for i in 0..groups.len() {
            let group = &groups[(turn + i) % groups.len()].1;
            if round < group.len() && choices.len() < 3 {
                choices.push(group[(turn + round) % group.len()].clone());
            }
        }
        if choices.len() >= 3 {
            break;
        }
    }
    choices
}

pub fn build(folder: &Path, saved: &[Song], turn: i64, cloud: &SoundCloud) -> Result<Feed, String> {
    let mut seeds = seeds(saved, turn);
    let mut candidates = vec![];
    for seed in seeds.iter_mut().filter(|s| s.is_local()) {
        if seed.duration_ms == 0 && Path::new(&seed.file_path).exists() {
            seed.update(&local::read(Path::new(&seed.file_path), None));
        }
        if !style_query(seed).is_empty() {
            continue;
        }
        let artist = if seed.artist == NOBODY { "" } else { &seed.artist };
        let matches = cloud.search(format!("{artist} {}", seed.name).trim(), 20)?;
        let exact = if artist.is_empty() {
            matches.iter().find(|s| clean(&s.name) == clean(&seed.name) && seed.duration_ms > 0 && (s.duration_ms - seed.duration_ms).abs() < 3000)
        } else {
            best_match(&seed.name, artist, &matches)
        };
        match exact.cloned() {
            Some(song) => *seed = song,
            None => candidates.extend(matches),
        }
    }
    let ids: Vec<String> = seeds.iter().filter(|s| !s.is_local()).map(|s| s.id.clone()).collect();
    for fresh in cloud.tracks(&ids.iter().map(String::as_str).collect::<Vec<_>>())? {
        if let Some(seed) = seeds.iter_mut().find(|s| s.id == fresh.id) {
            seed.update(&fresh);
        }
    }
    for id in &ids {
        candidates.extend(cloud.related(id).unwrap_or_default());
    }
    let mut styles: Vec<String> = vec![];
    for style in seeds.iter().map(style_query).filter(|s| !s.is_empty()) {
        if !styles.iter().any(|s| s.eq_ignore_ascii_case(style)) {
            styles.push(style.to_owned());
        }
    }
    let query = styles.first().cloned().unwrap_or_else(|| if candidates.is_empty() { seeds[0].artist.clone() } else { String::new() });
    if !query.is_empty() && query != NOBODY {
        match cloud.search(&query, 30) {
            Ok(found) => candidates.extend(found),
            Err(e) if candidates.is_empty() => return Err(e),
            Err(_) => {}
        }
    }
    let first = rank(saved, &seeds, &candidates, turn);
    let limit = Instant::now() + Duration::from_millis(3800);
    if seeds.iter().any(|s| !s.waveform.is_empty()) {
        let best: HashSet<String> = first.iter().take(8).map(|s| s.id.clone()).collect();
        for song in seeds.iter_mut().chain(candidates.iter_mut().filter(|c| best.contains(&c.id))) {
            if Instant::now() < limit {
                load_shape(song);
            }
        }
    }
    let songs = rank(saved, &seeds, &candidates, turn);
    let note = if styles.is_empty() { format!("{SIMILAR}„{}”", seeds[0].name) } else { styles.join("  ·  ") };
    let feed = Feed { profile: profile(saved), created: now(), turn, note, songs };
    if !feed.songs.is_empty() {
        let _ = serde_json::to_vec(&feed).map(|data| write_safely(&folder.join("discovery.json"), &data));
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, artist: &str, name: &str, genre: &str) -> Song {
        Song { id: id.into(), artist: artist.into(), name: name.into(), genre: genre.into(), ..Default::default() }
    }

    #[test]
    fn style_decides_and_saved_songs_stay_out() {
        let saved = vec![song("1", "A", "Jeden", "Phonk"), song("2", "B", "Dwa", "Hip-Hop")];
        let candidates = vec![
            song("1", "A", "Jeden", "Phonk"),
            song("9", "a", "JEDEN!", "Phonk"),
            song("3", "C", "Trzy", "Phonk"),
            song("4", "D", "Cztery", "Polka"),
            song("5", "E", "Pięć", "Trap"),
        ];
        let ids: Vec<_> = rank(&saved, &saved, &candidates, 3).into_iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!((ids[0].as_str(), ids[2].as_str()), ("3", "4"));
        let same: Vec<Song> = (10..40).map(|i| song(&i.to_string(), "Jeden", &format!("T{i}"), "Phonk")).collect();
        assert_eq!(rank(&saved, &saved, &same, 1).len(), 12);
    }

    #[test]
    fn seeds_come_from_different_styles() {
        let mut saved: Vec<Song> = (0..9).map(|i| song(&i.to_string(), "A", "x", "Phonk")).collect();
        saved.push(song("20", "B", "y", "Jazz"));
        let kinds: HashSet<String> = seeds(&saved, 5).into_iter().map(|s| s.genre).collect();
        assert_eq!(kinds.len(), 2);
        assert_eq!(seeds(&saved[..1], 7).len(), 1);
        let shape = describe(&(0..100).map(|i| (i % 10) as f64).collect::<Vec<_>>()).unwrap();
        assert!(shape.iter().all(|v| (0. ..=1.).contains(v)));
    }
}

