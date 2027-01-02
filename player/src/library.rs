//! Playlists, settings and listening time. The file format is the one Lunora 2 for Windows uses,
//! so both an update and a return to the older version keep every playlist.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::language::tr;
use crate::{dsp, platform};

/// Treat an explicit null like a missing field. Old versions could write either.
fn lenient<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Song {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub artist: String,
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub file_path: String,
    #[serde(deserialize_with = "lenient")]
    pub image: String,
    #[serde(deserialize_with = "lenient")]
    pub import_key: String,
    pub import_position: Option<i64>,
    #[serde(deserialize_with = "lenient")]
    pub genre: String,
    #[serde(deserialize_with = "lenient")]
    pub tags: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub bpm: f64,
    #[serde(deserialize_with = "lenient")]
    pub waveform: String,
    #[serde(deserialize_with = "lenient")]
    pub duration_ms: i64,
    /// The saved track this one was recommended for.
    #[serde(skip)]
    pub seed: String,
    #[serde(skip)]
    pub shape: Option<[f64; 3]>,
}

impl Song {
    pub fn key(&self) -> &str {
        if self.id.is_empty() { &self.file_path } else { &self.id }
    }
    pub fn is_local(&self) -> bool {
        !self.file_path.is_empty()
    }
    /// The song without its place in an imported playlist.
    pub fn plain(&self) -> Song {
        Song { import_key: String::new(), import_position: None, seed: String::new(), ..self.clone() }
    }
    pub fn update(&mut self, from: &Song) {
        if !from.genre.is_empty() {
            self.genre = from.genre.clone();
        }
        if !from.tags.is_empty() {
            self.tags = from.tags.clone();
        }
        if from.bpm > 0. {
            self.bpm = from.bpm;
        }
        if !from.waveform.is_empty() {
            self.waveform = from.waveform.clone();
        }
        if self.duration_ms <= 0 {
            self.duration_ms = from.duration_ms;
        }
    }
}

pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Missing {
    #[serde(deserialize_with = "lenient")]
    pub key: String,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub artist: String,
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    pub position: Option<i64>,
}

static UID: AtomicU64 = AtomicU64::new(1);
fn next_uid() -> u64 {
    UID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Playlist {
    /// Identity while the program runs. Names may repeat.
    #[serde(skip, default = "next_uid")]
    pub uid: u64,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub spotify: String,
    #[serde(deserialize_with = "lenient")]
    pub source: String,
    #[serde(deserialize_with = "lenient")]
    pub shuffle: bool,
    #[serde(deserialize_with = "lenient")]
    pub songs: Vec<Song>,
    #[serde(deserialize_with = "lenient")]
    pub missing: Vec<Missing>,
}

impl Default for Playlist {
    fn default() -> Self {
        Playlist {
            uid: next_uid(),
            name: String::new(),
            spotify: String::new(),
            source: String::new(),
            shuffle: false,
            songs: vec![],
            missing: vec![],
        }
    }
}

impl Playlist {
    pub fn named(name: impl Into<String>) -> Self {
        Playlist { name: name.into(), ..Default::default() }
    }
    pub fn link(&self) -> &str {
        if self.source.is_empty() { &self.spotify } else { &self.source }
    }
    pub fn cover(&self) -> &str {
        self.songs.iter().find(|s| !s.image.is_empty()).map_or("", |s| &s.image)
    }
    pub fn summary(&self) -> String {
        let minutes = self.songs.iter().map(|s| s.duration_ms).sum::<i64>() / 60000;
        let time = match minutes {
            0 => String::new(),
            1..60 => format!("  ·  {minutes} min"),
            _ => format!("  ·  {} h {} min", minutes / 60, minutes % 60),
        };
        match self.songs.len() {
            1 => trf!("1 utw.{time}", "1 song{time}"),
            n => trf!("{n} utw.{time}", "{n} songs{time}"),
        }
    }
    pub fn contains(&self, key: &str) -> bool {
        self.songs.iter().any(|s| s.key() == key)
    }
}

/// Hues in degrees, the rest in percent. `auto` takes the backdrop from the current cover.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Look {
    pub auto: bool,
    pub accent: i32,
    pub tint: i32,
    pub colour: i32,
    pub light: i32,
    pub glass: i32,
    /// Black and white everywhere, covers included.
    pub mono: bool,
    /// Light on the rims follows the pointer.
    pub follow: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look { auto: true, accent: 155, tint: 190, colour: 50, light: 50, glass: 50, mono: false, follow: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Library {
    #[serde(deserialize_with = "lenient")]
    pub playlists: Vec<Playlist>,
    #[serde(deserialize_with = "lenient")]
    pub presets: IndexMap<String, Vec<f64>>,
    pub eq: bool,
    #[serde(deserialize_with = "lenient")]
    pub gains: Vec<f64>,
    pub studio: bool,
    #[serde(deserialize_with = "lenient")]
    pub studio_gains: Vec<f64>,
    #[serde(deserialize_with = "lenient")]
    pub studio_presets: IndexMap<String, Vec<f64>>,
    pub normalize: bool,
    pub data_saver: bool,
    #[serde(deserialize_with = "lenient")]
    /// Versions before 3.0 asked for an ID. Kept so that they still find it.
    pub discord_id: String,
    pub discord_enabled: bool,
    pub volume: i32,
    #[serde(deserialize_with = "lenient")]
    pub look: Look,
    /// `pl`, `en` or empty for the language of the system.
    #[serde(deserialize_with = "lenient")]
    pub language: String,
    /// Fields written by a newer version survive a save.
    #[serde(flatten)]
    pub other: IndexMap<String, Value>,
}

impl Default for Library {
    fn default() -> Self {
        Library {
            playlists: vec![],
            presets: IndexMap::new(),
            eq: true,
            gains: vec![0.; 6],
            studio: false,
            studio_gains: dsp::REFERENCE.to_vec(),
            studio_presets: IndexMap::new(),
            normalize: true,
            data_saver: false,
            discord_id: String::new(),
            discord_enabled: false,
            volume: 75,
            look: Look::default(),
            language: String::new(),
            other: IndexMap::new(),
        }
    }
}

impl Library {
    pub fn active_gains(&self) -> &[f64] {
        if self.studio { &self.studio_gains } else { &self.gains }
    }
    pub fn active_gains_mut(&mut self) -> &mut Vec<f64> {
        if self.studio { &mut self.studio_gains } else { &mut self.gains }
    }
    pub fn custom_presets(&self) -> &IndexMap<String, Vec<f64>> {
        if self.studio { &self.studio_presets } else { &self.presets }
    }
    pub fn playlist(&self, uid: u64) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.uid == uid)
    }
    pub fn playlist_mut(&mut self, uid: u64) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|p| p.uid == uid)
    }
    /// Every saved song once.
    pub fn saved(&self) -> Vec<Song> {
        let mut seen = HashSet::new();
        self.playlists.iter().flat_map(|p| &p.songs).filter(|s| seen.insert(s.key().to_owned())).cloned().collect()
    }

    fn check(mut self) -> Self {
        if self.gains.len() != 6 || self.gains.iter().any(|g| !g.is_finite()) {
            self.gains = vec![0.; 6];
        }
        if self.studio_gains.len() != 10 || self.studio_gains.iter().any(|g| !g.is_finite()) {
            self.studio_gains = dsp::REFERENCE.to_vec();
        }
        self.volume = self.volume.clamp(0, 100);
        let look = &mut self.look;
        look.accent = look.accent.clamp(0, 360);
        look.tint = look.tint.clamp(0, 360);
        for value in [&mut look.colour, &mut look.light, &mut look.glass] {
            *value = (*value).clamp(0, 100);
        }
        self
    }

    fn parse(text: &str) -> Result<(Self, HashMap<String, Entry>), String> {
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if value.get("lists").is_some_and(Value::is_array) {
            return Ok(from_linux(&value));
        }
        if !value.get("Playlists").is_some_and(Value::is_array) {
            return Err(tr("Nie można odczytać biblioteki.", "Could not read the library.").into());
        }
        Ok((serde_json::from_value::<Library>(value).map_err(|e| e.to_string())?.check(), HashMap::new()))
    }
}

/// Read the library of the GTK version: seconds, lower case keys and file addresses.
fn from_linux(root: &Value) -> (Library, HashMap<String, Entry>) {
    fn text(v: &Value, key: &str) -> String {
        v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
    }
    fn get<T: DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
        v.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
    }
    fn song(v: &Value) -> Song {
        let id = text(v, "id");
        let file = id.strip_prefix("file://").map(unescape);
        Song {
            name: text(v, "title"),
            artist: text(v, "artist"),
            id: if file.is_some() { String::new() } else { id },
            file_path: file.unwrap_or_default(),
            image: text(v, "image"),
            import_key: String::new(),
            import_position: v.get("import_position").and_then(Value::as_i64),
            genre: text(v, "genre"),
            tags: get(v, "tags").unwrap_or_default(),
            bpm: get(v, "bpm").unwrap_or_default(),
            waveform: text(v, "wave"),
            duration_ms: (get::<f64>(v, "duration").unwrap_or_default() * 1000.).round() as i64,
            ..Default::default()
        }
    }
    let empty = vec![];
    let rows = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).unwrap_or(&empty).clone();
    let playlists = rows(root, "lists")
        .iter()
        .map(|list| {
            let link = text(list, "source");
            let spotify = !link.is_empty() && !link.contains(':');
            Playlist {
                name: text(list, "name"),
                spotify: if spotify { link.clone() } else { String::new() },
                source: if spotify { String::new() } else { link },
                shuffle: get(list, "shuffle").unwrap_or_default(),
                songs: rows(list, "songs").iter().map(song).collect(),
                missing: rows(list, "missing")
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        let key = text(row, "key");
                        Missing {
                            key: format!("{key}#{i}"),
                            name: text(row, "title"),
                            artist: text(row, "artist"),
                            id: key,
                            position: row.get("position").and_then(Value::as_i64),
                        }
                    })
                    .collect(),
                ..Default::default()
            }
        })
        .collect();
    let look = root.get("look").cloned().unwrap_or(Value::Null);
    let base = Look::default();
    let number = |key: &str, other: i32| get::<f64>(&look, key).map_or(other, |v| v.round() as i32);
    let library = Library {
        playlists,
        presets: get(root, "presets").unwrap_or_default(),
        eq: get(root, "enabled").unwrap_or(true),
        gains: get(root, "eq").unwrap_or_default(),
        studio: get(root, "studio").unwrap_or_default(),
        studio_gains: get(root, "studio_eq").unwrap_or_default(),
        studio_presets: get(root, "studio_presets").unwrap_or_default(),
        normalize: get(root, "normalize").unwrap_or(true),
        data_saver: get(root, "saver").unwrap_or_default(),
        discord_id: text(root, "discord_id"),
        discord_enabled: get(root, "discord_enabled").unwrap_or_default(),
        // The old slider was linear. This one is cubic, so convert to the same loudness.
        volume: (get::<f64>(root, "volume").unwrap_or(0.75).clamp(0., 1.).cbrt() * 100.).round() as i32,
        look: Look {
            auto: get(&look, "auto").unwrap_or(true),
            accent: number("accent", base.accent),
            tint: number("tint", base.tint),
            colour: number("colour", base.colour),
            light: number("light", base.light),
            glass: number("glass", base.glass),
            ..base
        },
        language: String::new(),
        other: IndexMap::new(),
    };
    let mut stats = HashMap::new();
    if let Some(old) = root.get("stats").and_then(Value::as_object) {
        for entry in old.values() {
            let song = song(entry.get("song").unwrap_or(&Value::Null));
            let ms = (get::<f64>(entry, "seconds").unwrap_or_default() * 1000.) as i64;
            if ms > 0 && !song.key().is_empty() {
                stats.insert(stat_key(&song), Entry { name: song.name, artist: song.artist, image: song.image, ms });
            }
        }
    }
    (library.check(), stats)
}

pub fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| text.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// Write a file so that a power cut leaves either the old or the new content.
pub fn write_safely(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension("tmp");
    let mut file = fs::File::create(&temp)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    // A virus scanner can hold the target for a moment.
    let mut tries = 0;
    loop {
        match fs::rename(&temp, path) {
            Err(e) if tries < 4 && e.kind() == io::ErrorKind::PermissionDenied => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(40 * tries));
            }
            result => return result,
        }
    }
}

/// Writes on its own thread, so the window never waits for the disk. Only the newest version of a file is written.
pub struct Disk {
    queue: Option<mpsc::Sender<(PathBuf, Vec<u8>)>>,
    thread: Option<JoinHandle<()>>,
    failed: Arc<AtomicBool>,
}

impl Disk {
    pub fn new() -> Self {
        let (queue, jobs) = mpsc::channel::<(PathBuf, Vec<u8>)>();
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let thread = crate::work::thread("disk", move || {
            while let Ok(first) = jobs.recv() {
                let mut latest: IndexMap<PathBuf, Vec<u8>> = IndexMap::from([first]);
                latest.extend(jobs.try_iter());
                for (path, data) in latest {
                    flag.store(write_safely(&path, &data).is_err(), Ordering::Relaxed);
                }
            }
        });
        Disk { queue: Some(queue), thread, failed }
    }
    pub fn write(&self, path: PathBuf, value: &impl Serialize) {
        if let (Ok(data), Some(queue)) = (serde_json::to_vec(value), &self.queue) {
            let _ = queue.send((path, data));
        }
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        self.queue = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub struct Opened {
    pub library: Library,
    pub stats: HashMap<String, Entry>,
    pub notice: Option<&'static str>,
}

pub fn store(folder: &Path) -> PathBuf {
    folder.join(platform::LIBRARY_FILE)
}

/// Read the library, or the newest good copy when the file is damaged or missing.
pub fn open(folder: &Path) -> io::Result<Opened> {
    fs::create_dir_all(folder)?;
    let path = store(folder);
    let copies = folder.join("backups");
    for candidate in [path.clone(), folder.join("library.json")] {
        let text = match fs::read(&candidate) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        match Library::parse(&text) {
            Ok((library, stats)) => {
                if !library.playlists.is_empty() {
                    protect(&candidate, &copies);
                }
                return Ok(Opened { library, stats, notice: None });
            }
            // Keep the damaged file for a manual rescue. Never write over it.
            Err(_) => fs::rename(&candidate, folder.join(format!("library-damaged-{}.json", platform::stamp())))?,
        }
    }
    for copy in list_copies(&copies) {
        let Ok(text) = fs::read_to_string(&copy) else { continue };
        let Ok((library, stats)) = Library::parse(&text) else { continue };
        write_safely(&path, &serde_json::to_vec(&library)?)?;
        return Ok(Opened { library, stats, notice: Some(tr("Przywrócono playlisty z kopii zapasowej.", "Your playlists were restored from a backup.")) });
    }
    Ok(Opened { library: Library::default(), stats: HashMap::new(), notice: None })
}

fn list_copies(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("library-") && n.ends_with(".json")))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files
}

/// One copy a day, made before this version of the app gets to change the playlists.
fn protect(store: &Path, folder: &Path) {
    let copy = folder.join(format!("library-{}.json", &platform::stamp()[..8]));
    if !copy.exists() {
        let _ = fs::create_dir_all(folder).and_then(|_| fs::copy(store, copy));
    }
    for old in list_copies(folder).into_iter().skip(5) {
        let _ = fs::remove_file(old);
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Entry {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub artist: String,
    #[serde(deserialize_with = "lenient")]
    pub image: String,
    pub ms: i64,
}

fn stat_key(song: &Song) -> String {
    if song.id.is_empty() { format!("file:{}", song.file_path.to_uppercase()) } else { format!("sc:{}", song.id) }
}

/// Listening time. Only sound that was really played counts.
pub struct Stats {
    path: PathBuf,
    tracks: HashMap<String, Entry>,
    last: Option<i64>,
    pending: i64,
    pub total: i64,
    pub unreadable: bool,
}

impl Stats {
    pub fn open(folder: &Path, imported: HashMap<String, Entry>) -> Self {
        let path = folder.join("listening.json");
        let (tracks, unreadable) = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_or_else(|_| (HashMap::new(), true), |t| (t, false)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (imported, false),
            Err(_) => (HashMap::new(), true),
        };
        let total = tracks.values().map(|t: &Entry| t.ms).sum();
        Stats { path, tracks, last: None, pending: 0, total, unreadable }
    }

    /// `heard` is the time of audio the sound card has played since the track started, without jumps.
    pub fn progress(&mut self, song: &Song, heard: i64, disk: &Disk) {
        let before = self.last.replace(heard).unwrap_or(heard);
        let ms = heard - before;
        if ms <= 0 {
            return;
        }
        let entry = self.tracks.entry(stat_key(song)).or_default();
        *entry = Entry { name: song.name.clone(), artist: song.artist.clone(), image: song.image.clone(), ms: entry.ms + ms };
        self.total += ms;
        self.pending += ms;
        if self.pending >= 15000 {
            self.save(disk);
        }
    }
    pub fn restart(&mut self) {
        self.last = None;
    }
    pub fn save(&mut self, disk: &Disk) {
        if self.pending > 0 && !self.unreadable {
            disk.write(self.path.clone(), &self.tracks);
            self.pending = 0;
        }
    }
    pub fn top(&self, count: usize) -> Vec<Entry> {
        let mut all: Vec<_> = self.tracks.values().collect();
        all.sort_by_key(|e| std::cmp::Reverse(e.ms));
        all.into_iter().take(count).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lunora-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const WINDOWS: &str = r#"{"Playlists":[{"Name":"G","Spotify":"","Source":"sc:/a/sets/b","Shuffle":true,"Songs":[
        {"Name":"Za\u017C\u00F3\u0142\u0107","Artist":"A","Id":"123","FilePath":"","Image":"","ImportKey":"sc:123#0","ImportPosition":4,"Genre":"Rap","Tags":["x"],"Bpm":140.5,"Waveform":"","DurationMs":61000},
        {"Name":"plik","Artist":null,"Id":"","FilePath":"C:\\m\\a.mp3","DurationMs":1000}],
        "Missing":[{"Key":"k#0","Name":"n","Artist":"a","Id":"k","Position":2}]}],
        "Presets":{"Moje":[1,2,3,4,5,6]},"Eq":true,"Gains":[0,1,0,0,0,0],"Studio":true,"StudioGains":[1,2,3,4,5,6,7,8,9,10],"StudioPresets":{},
        "Normalize":false,"DataSaver":true,"DiscordId":"1","DiscordEnabled":false,"Volume":33,"Look":{"Auto":false,"Accent":10,"Tint":20,"Colour":30,"Light":40,"Glass":60},"Future":{"a":1}}"#;

    #[test]
    fn windows_library_round_trip() {
        let (library, _) = Library::parse(WINDOWS).unwrap();
        let list = &library.playlists[0];
        assert_eq!((list.name.as_str(), list.songs.len(), list.missing.len()), ("G", 2, 1));
        assert_eq!(list.songs[0].name, "Zażółć");
        assert_eq!(list.summary(), "2 utw.  ·  1 min");
        assert_eq!((library.volume, library.look.accent, library.look.mono), (33, 10, false));
        let text = serde_json::to_string(&library).unwrap();
        let old: Value = serde_json::from_str(WINDOWS).unwrap();
        let new: Value = serde_json::from_str(&text).unwrap();
        // The older version reads the same names and values back.
        assert_eq!(old["Presets"]["Moje"][5].as_f64(), new["Presets"]["Moje"][5].as_f64());
        assert_eq!(old["Playlists"][0]["Songs"][0], new["Playlists"][0]["Songs"][0]);
        assert_eq!(new["Future"]["a"], 1);
        assert_eq!(new["Playlists"][0]["Songs"][1]["FilePath"], "C:\\m\\a.mp3");
    }

    #[test]
    fn linux_library_is_imported_and_left_alone() {
        let dir = folder("linux");
        let old = r#"{"lists":[{"name":"Rock","songs":[{"id":"55","title":"T","artist":"B","duration":62.5,"image":"","import_position":1},
            {"id":"file:///home/a/Moja%20muzyka/%C5%BC.mp3","title":"L","artist":"Plik lokalny","duration":3}],
            "missing":[{"key":"yt:abcdefghijk","title":"x","artist":"y","position":0}],"source":"4uLU6hMCjMI75M1A2tKUQC","shuffle":true}],
            "stats":{"55":{"song":{"id":"55","title":"T","artist":"B"},"seconds":90.5}},"volume":0.125,"eq":[1,0,0,0,0,0],"look":{"accent":200,"glass":70}}"#;
        fs::write(dir.join("library.json"), old).unwrap();
        let opened = open(&dir).unwrap();
        let list = &opened.library.playlists[0];
        assert_eq!(list.songs[0].duration_ms, 62500);
        assert_eq!(list.songs[1].file_path, "/home/a/Moja muzyka/ż.mp3");
        assert_eq!((list.spotify.as_str(), list.source.as_str(), list.shuffle), ("4uLU6hMCjMI75M1A2tKUQC", "", true));
        assert_eq!((opened.library.volume, opened.library.look.accent, opened.library.look.tint), (50, 200, 190));
        assert_eq!(opened.stats["sc:55"].ms, 90500);
        assert_eq!(fs::read_to_string(dir.join("library.json")).unwrap(), old);
        assert_eq!(list_copies(&dir.join("backups")).len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_library_comes_back_from_the_copy() {
        let dir = folder("damaged");
        fs::write(store(&dir), WINDOWS).unwrap();
        open(&dir).unwrap();
        fs::write(store(&dir), "{\"Playlists\":[").unwrap();
        let opened = open(&dir).unwrap();
        assert!(opened.notice.is_some());
        assert_eq!(opened.library.playlists[0].songs.len(), 2);
        assert!(fs::read_dir(&dir).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("library-damaged-")));
        assert!(open(&dir).unwrap().notice.is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stats_ignore_jumps_and_survive_restart() {
        let dir = folder("stats");
        let disk = Disk::new();
        let song = Song { id: "9".into(), name: "S".into(), ..Default::default() };
        let mut stats = Stats::open(&dir, HashMap::new());
        for heard in [0, 400, 900] {
            stats.progress(&song, heard, &disk);
        }
        stats.restart();
        stats.progress(&song, 50000, &disk);
        stats.progress(&song, 50100, &disk);
        assert_eq!(stats.total, 1000);
        stats.save(&disk);
        drop(disk);
        assert_eq!(Stats::open(&dir, HashMap::new()).top(1)[0].ms, 1000);
        fs::remove_dir_all(dir).unwrap();
    }
}
