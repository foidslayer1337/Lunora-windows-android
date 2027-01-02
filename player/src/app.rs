//! The state of the window and everything the user can do.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::Context;

use crate::covers::{Covers, Done};
use crate::decode::{Source, is_audio};
use crate::discord::{self, Discord};
use crate::dsp;
use crate::glass::Field;
use crate::language::{self, Text, show, tr};
use crate::library::{self, Disk, Library, Look, Missing, Playlist, Song, Stats};
use crate::platform::{self, Command, Playing};
use crate::player::{Note, Playback};
use crate::soundcloud::SoundCloud;
use crate::{discovery, import, local, work};

const FOR_YOU: Text = ("Dla Ciebie", "For You");
const CHOOSING: Text = ("Dobieram utwory z Twoich playlist…", "Choosing songs based on your playlists…");

/// Names of the built-in presets in both languages, so that changing the language never makes two alike.
const RESERVED: [&str; 18] =
    ["Ręcznie", "Custom", "Wzorzec C", "Reference C", "Płasko", "Flat", "Bas", "Bass", "Głęboki bas", "Deep bass", "Wokal", "Vocal", "Hip-hop", "Elektronika", "Electronic", "Rock", "Pełnia", "Full"];

pub type Job = Box<dyn FnOnce(&mut App) + Send>;

/// The way back to the window from other threads.
#[derive(Clone)]
pub struct Hub {
    jobs: mpsc::Sender<Job>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Hub {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> (Hub, mpsc::Receiver<Job>) {
        let (jobs, inbox) = mpsc::channel();
        (Hub { jobs, wake: Arc::new(wake) }, inbox)
    }
    pub fn post(&self, job: impl FnOnce(&mut App) + Send + 'static) {
        if self.jobs.send(Box::new(job)).is_ok() {
            (self.wake)();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Search,
    Library,
    Player,
    Stats,
    Settings,
}

/// Where a song on the screen comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Results,
    Playlist(u64),
}

pub enum Then {
    NewList(Option<Song>),
    Rename(u64),
    Preset,
}

pub enum Dialog {
    Prompt { title: &'static str, hint: &'static str, text: String, then: Then },
    Import { link: String },
    Remove { uid: u64, name: String },
}

pub enum Act {
    Play(Place, usize),
    Choose(Song),
    AddTo(Song, u64),
    Move(u64, usize, i32),
    Remove(u64, usize),
    Open(u64),
    Ask(Dialog),
    Menu(egui::Pos2, Vec<Item>),
}

pub struct Item {
    pub text: String,
    pub act: Option<Act>,
}

pub struct Menu {
    pub at: egui::Pos2,
    pub items: Vec<Item>,
    pub since: Instant,
}

pub struct Import {
    pub cancel: Arc<AtomicBool>,
    id: u64,
    pub label: String,
}

pub struct App {
    pub hub: Hub,
    pub folder: PathBuf,
    pub disk: Disk,
    pub library: Library,
    pub stats: Stats,
    pub player: Playback,
    cloud: Arc<SoundCloud>,
    pub covers: Covers,
    pub discord: Discord,
    pub media: Option<platform::Media>,

    pub page: Page,
    pub page_since: Instant,
    pub detail: Option<u64>,
    pub results: Vec<Song>,
    pub heading: Text,
    pub home: bool,
    pub feed_note: String,
    pub feed_busy: bool,
    pub query: String,
    pub focus_query: bool,
    /// Counts lookups, so a late answer to an old question is ignored.
    turn: u64,
    pub import: Option<Import>,
    pub show_missing: bool,
    pub toast: String,
    pub toast_since: Instant,

    pub dialog: Option<Dialog>,
    pub dialog_since: Instant,
    pub menu: Option<Menu>,

    pub full: bool,
    pub cinema: bool,
    pub moved: Instant,
    pub band: usize,
    pub preset: String,
    pub audible: i32,
    pub discord_note: Text,

    /// Pictures on their way to the graphics card.
    arrived: Vec<Done>,
    lights: Option<Field>,
    lit: String,
    cover_file: Option<PathBuf>,
    /// The backdrop has to be made again. True when it should fade in.
    pub relight: Option<bool>,
    look_changed: Option<Instant>,
    lengths_busy: bool,
    lengths_retry: HashMap<String, Instant>,
    /// Keys of rows on the screen whose length is not known.
    pub lengths_wanted: Vec<Song>,
}

impl App {
    pub fn new(folder: PathBuf, opened: library::Opened, hub: Hub) -> App {
        let library::Opened { library, stats, notice } = opened;
        let cloud = Arc::new(SoundCloud::new(&folder));
        let source = cloud.clone();
        let resolver = Arc::new(move |song: &Song, ask: crate::player::Ask| {
            if ask.fresh {
                source.forget(&song.id);
            }
            source.stream(&song.id, ask.saver).map(|s| (Source::Stream(s.hls), s.label))
        });
        let (to_player, to_covers) = (hub.clone(), hub.clone());
        let post = Arc::new(move |note: Note| to_player.post(move |app| app.heard(note)));
        let covers = Covers::new(&folder, move |done: Done| to_covers.post(move |app| app.pictured(done)));
        App {
            player: Playback::new(&library, resolver, post),
            stats: Stats::open(&folder, stats),
            covers,
            cloud,
            disk: Disk::new(),
            discord: Discord::default(),
            media: None,
            page: Page::Search,
            page_since: Instant::now(),
            detail: None,
            results: vec![],
            heading: FOR_YOU,
            home: true,
            feed_note: String::new(),
            feed_busy: false,
            query: String::new(),
            focus_query: false,
            turn: 0,
            import: None,
            show_missing: false,
            toast: notice.unwrap_or_default().to_owned(),
            toast_since: Instant::now(),
            dialog: None,
            dialog_since: Instant::now(),
            menu: None,
            full: false,
            cinema: false,
            moved: Instant::now(),
            band: 0,
            preset: String::new(),
            audible: if library.volume > 0 { library.volume } else { 75 },
            discord_note: discord::OFF,
            arrived: vec![],
            lights: None,
            lit: String::new(),
            cover_file: None,
            relight: Some(false),
            look_changed: None,
            lengths_busy: false,
            lengths_retry: HashMap::new(),
            lengths_wanted: vec![],
            hub,
            folder,
            library,
        }
    }

    pub fn save(&self) {
        self.disk.write(library::store(&self.folder), &self.library);
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = text.into();
        self.toast_since = Instant::now();
    }

    // Pages

    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.page_since = Instant::now();
            self.covers.forget_orders();
        }
        if page == Page::Search && self.home {
            self.go_home(false);
        }
    }

    pub fn open_tab(&mut self, page: Page) {
        if page == Page::Library && self.detail.take().is_some() && self.page == page {
            self.page_since = Instant::now();
        }
        self.go(page);
    }

    pub fn open_list(&mut self, uid: u64) {
        self.detail = Some(uid);
        self.show_missing = false;
        self.page_since = Instant::now();
        self.go(Page::Library);
        let first = self.library.playlist(uid).and_then(|p| p.songs.first()).cloned();
        self.player.preview(first.as_ref());
    }

    // Search and "Dla Ciebie"

    pub fn go_home(&mut self, again: bool) {
        self.home = true;
        self.heading = FOR_YOU;
        let saved = self.library.saved();
        if saved.is_empty() {
            self.results.clear();
            self.feed_note.clear();
            return;
        }
        if self.feed_busy {
            return;
        }
        let profile = discovery::profile(&saved);
        let cached = discovery::read(&self.folder, &profile);
        if let Some(feed) = &cached {
            self.results = feed.songs.clone();
            self.feed_note = discovery::note(&feed.note);
            if !again && !feed.old() {
                return;
            }
        } else {
            self.results.clear();
        }
        if self.import.is_some() {
            self.feed_note = tr("Polecenia będą dostępne po imporcie.", "Suggestions will be back after the import.").into();
            return;
        }
        self.feed_busy = true;
        self.feed_note = show(CHOOSING).into();
        let turn = cached.as_ref().map_or(discovery::now() as i64 / 86400, |f| f.turn + 1);
        let (hub, folder, cloud, shown) = (self.hub.clone(), self.folder.clone(), self.cloud.clone(), cached.is_some());
        work::thread("discovery", move || {
            let feed = discovery::build(&folder, &saved, turn, &cloud);
            hub.post(move |app| {
                app.feed_busy = false;
                if !app.home {
                    return;
                }
                app.feed_note = match feed {
                    Ok(feed) if !feed.songs.is_empty() => {
                        app.results = feed.songs;
                        discovery::note(&feed.note)
                    }
                    Ok(_) => tr("Brak nowych propozycji. Spróbuj odświeżyć później.", "No new suggestions. Try refreshing later.").into(),
                    Err(_) if shown => tr("Pokazuję ostatnie zapisane propozycje.", "Showing the last saved suggestions.").into(),
                    Err(_) => tr("Nie udało się pobrać poleceń. Spróbuj ponownie.", "Could not get suggestions. Try again.").into(),
                };
            });
        });
    }

    pub fn leave_results(&mut self) {
        self.turn += 1;
        self.query.clear();
        self.say("");
        self.go_home(false);
    }

    fn show_results(&mut self, songs: Vec<Song>, heading: Text) {
        self.home = false;
        self.heading = heading;
        self.results = songs;
        let first = self.results.first().cloned();
        self.player.preview(first.as_ref());
    }

    pub fn search(&mut self) {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return self.leave_results();
        }
        if let Some(key) = import::playlist_key(&query) {
            return self.import_list(key, false);
        }
        self.turn += 1;
        let (turn, hub, cloud) = (self.turn, self.hub.clone(), self.cloud.clone());
        self.say(tr("Szukam na SoundCloud…", "Searching SoundCloud…"));
        work::thread("search", move || {
            let found = import::spotify_track(&query).and_then(|q| cloud.search(q.as_deref().unwrap_or(&query), 40));
            hub.post(move |app| {
                if app.turn != turn {
                    return;
                }
                match found {
                    Ok(songs) => {
                        app.say(if songs.is_empty() { trf!("Brak wyników dla „{query}”.", "No results for “{query}”.") } else { String::new() });
                        app.show_results(songs, ("Wyniki wyszukiwania", "Search results"));
                    }
                    Err(e) => app.say(e),
                }
            });
        });
    }

    // Files

    pub fn load_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.turn += 1;
        let (turn, hub, folder) = (self.turn, self.hub.clone(), self.folder.clone());
        if paths.len() > 1 {
            self.say(tr("Czytam pliki…", "Reading files…"));
        }
        work::thread("tags", move || {
            let mut files = vec![];
            for path in paths {
                // A dropped folder means the music inside it.
                if path.is_dir() { gather(&path, &mut files, 4) } else { files.push(path) }
            }
            let songs: Vec<Song> = files.iter().filter(|p| p.is_file()).take(5000).map(|p| local::read(p, Some(&folder))).collect();
            hub.post(move |app| {
                if app.turn != turn {
                    return;
                }
                if songs.is_empty() {
                    return app.say(tr("Nie znalazłem tu plików audio.", "No audio files found here."));
                }
                app.say("");
                app.show_results(songs, ("Pliki z komputera", "Files from your computer"));
                app.go(Page::Search);
                app.player.start(&app.results, 0, None);
            });
        });
    }

    // Playlists

    pub fn act(&mut self, act: Act) {
        match act {
            Act::Play(place, at) => self.play_row(place, at),
            Act::Choose(song) => {
                let at = self.menu.as_ref().map_or(egui::Pos2::ZERO, |m| m.at);
                self.choose_list(song, at);
            }
            Act::AddTo(song, uid) => self.add(song, uid),
            Act::Move(uid, at, step) => {
                if let Some(list) = self.library.playlist_mut(uid) {
                    let to = at.saturating_add_signed(step as isize).min(list.songs.len().saturating_sub(1));
                    if at < list.songs.len() {
                        list.songs.swap(at, to);
                        self.changed(uid);
                    }
                }
            }
            Act::Remove(uid, at) => {
                if let Some(list) = self.library.playlist_mut(uid).filter(|l| at < l.songs.len()) {
                    list.songs.remove(at);
                    self.changed(uid);
                }
            }
            Act::Open(uid) => self.open_list(uid),
            Act::Ask(dialog) => self.ask(dialog),
            Act::Menu(at, items) => self.menu = Some(Menu { at, items, since: Instant::now() }),
        }
    }

    fn changed(&mut self, uid: u64) {
        if let Some(list) = self.library.playlist(uid) {
            self.player.sync(list);
        }
        self.save();
    }

    pub fn ask(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.dialog_since = Instant::now();
    }

    pub fn play_row(&mut self, place: Place, at: usize) {
        let owner = match place {
            Place::Results => None,
            Place::Playlist(uid) => self.library.playlist(uid),
        };
        let songs = owner.map_or(&self.results, |p| &p.songs);
        let Some(song) = songs.get(at) else { return };
        if self.player.is_current(song, owner.map(|p| p.uid)) {
            return self.toggle();
        }
        self.player.start(songs, at, owner);
    }

    pub fn choose_list(&mut self, song: Song, at: egui::Pos2) {
        let mut items: Vec<Item> = self.library.playlists.iter().map(|p| Item { text: p.name.clone(), act: Some(Act::AddTo(song.clone(), p.uid)) }).collect();
        items.push(Item {
            text: tr("+  Nowa playlista", "+  New playlist").into(),
            act: Some(Act::Ask(Dialog::Prompt { title: tr("Nowa playlista", "New playlist"), hint: tr("Nazwa playlisty", "Playlist name"), text: String::new(), then: Then::NewList(Some(song)) })),
        });
        self.menu = Some(Menu { at, items, since: Instant::now() });
    }

    pub fn add(&mut self, song: Song, uid: u64) {
        let Some(list) = self.library.playlist_mut(uid) else { return };
        if list.contains(song.key()) {
            return self.say(tr("Utwór jest już na tej playliście.", "This song is already in the playlist."));
        }
        list.songs.push(song.plain());
        let name = list.name.clone();
        self.changed(uid);
        self.say(trf!("Dodano do {name}", "Added to {name}"));
    }

    pub fn answer(&mut self, text: String, then: Then) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        match then {
            Then::NewList(song) => {
                let list = Playlist::named(text);
                let uid = list.uid;
                self.library.playlists.push(list);
                match song {
                    Some(song) => self.add(song, uid),
                    None => {
                        self.save();
                        self.open_list(uid);
                    }
                }
            }
            Then::Rename(uid) => {
                if let Some(list) = self.library.playlist_mut(uid) {
                    list.name = text;
                    self.save();
                }
            }
            Then::Preset => {
                let taken = RESERVED.contains(&text.as_str());
                let name = if taken { text + tr(" (własny)", " (my own)") } else { text };
                let gains = self.library.active_gains().to_vec();
                let presets = if self.library.studio { &mut self.library.studio_presets } else { &mut self.library.presets };
                presets.insert(name.clone(), gains);
                self.preset = name;
                self.save();
            }
        }
    }

    pub fn remove_list(&mut self, uid: u64) {
        self.library.playlists.retain(|p| p.uid != uid);
        if self.detail == Some(uid) {
            self.detail = None;
        }
        self.save();
    }

    pub fn set_shuffle(&mut self, uid: u64, on: bool) {
        if let Some(list) = self.library.playlist_mut(uid) {
            list.shuffle = on;
            self.player.reorder(list);
            self.save();
        }
    }

    // Import

    pub fn import_list(&mut self, key: String, retry: bool) {
        if self.import.is_some() || key.is_empty() {
            return self.say(tr("Sprawdź playlistę i zakończ poprzedni import.", "Check the playlist and finish the previous import."));
        }
        self.turn += 1;
        let id = self.turn;
        let label = import::provider(&key).to_owned();
        self.import = Some(Import { cancel: Default::default(), id, label: label.clone() });
        self.say(trf!("{label}  ·  Odczytuję publiczną playlistę…", "{label}  ·  Reading the public playlist…"));
        let known = self.library.playlists.iter().find(|p| import::identity(p.link()) == import::identity(&key));
        if let Some(list) = known.filter(|_| retry) {
            let (uid, rows) = (list.uid, list.missing.clone());
            return self.match_rows(uid, rows);
        }
        let (hub, cloud) = (self.hub.clone(), self.cloud.clone());
        work::thread("import", move || {
            let list = import::read(&key, &cloud);
            hub.post(move |app| {
                if app.import.as_ref().is_none_or(|i| i.id != id) {
                    return;
                }
                match list {
                    Err(e) => app.end_import(e),
                    Ok((name, rows)) => {
                        let uid = match app.library.playlists.iter().find(|p| import::identity(p.link()) == import::identity(&key)) {
                            Some(list) => list.uid,
                            None => {
                                let mut list = Playlist::named(name);
                                if import::provider(&key) == "Spotify" { list.spotify = key } else { list.source = key }
                                let uid = list.uid;
                                app.library.playlists.push(list);
                                uid
                            }
                        };
                        app.match_rows(uid, rows);
                    }
                }
            });
        });
    }

    /// Look every row up on SoundCloud. Rows that are already there are skipped, so a stopped import goes on.
    fn match_rows(&mut self, uid: u64, mut rows: Vec<Missing>) {
        let (Some(list), Some(import)) = (self.library.playlist_mut(uid), &self.import) else { return };
        let (id, cancel, label) = (import.id, import.cancel.clone(), import.label.clone());
        let have: HashSet<&str> = list.songs.iter().map(|s| s.import_key.as_str()).collect();
        rows.retain(|r| !have.contains(r.key.as_str()));
        let mut known: HashSet<String> = list.missing.iter().map(|m| m.key.clone()).collect();
        list.missing.extend(rows.iter().filter(|r| known.insert(r.key.clone())).cloned());
        self.save();
        self.open_list(uid);
        if rows.is_empty() {
            return self.finish_import(uid, 0);
        }
        let (count, next, left) = (rows.len(), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (rows, direct) = (Arc::new(rows), label == "SoundCloud");
        // Rows of a SoundCloud list are known by number and come 16 at a time. Others need a search each.
        let step = if direct { 16 } else { 1 };
        let workers = if direct { 1 } else { 3 };
        left.store(workers, Ordering::Relaxed);
        for _ in 0..workers {
            let (rows, next, left, cancel, cloud, hub) = (rows.clone(), next.clone(), left.clone(), cancel.clone(), self.cloud.clone(), self.hub.clone());
            work::thread("match", move || {
                while !cancel.load(Ordering::Relaxed) {
                    let at = next.fetch_add(step, Ordering::Relaxed);
                    if at >= rows.len() {
                        break;
                    }
                    let part = &rows[at..(at + step).min(rows.len())];
                    let found: Vec<(Missing, Song)> = if direct {
                        let ids: Vec<&str> = part.iter().filter_map(|r| r.id.strip_prefix("sc:")).collect();
                        let songs = cloud.tracks(&ids).unwrap_or_default();
                        part.iter().filter_map(|r| Some((r.clone(), songs.iter().find(|s| r.id.strip_prefix("sc:") == Some(&s.id))?.clone()))).collect()
                    } else {
                        // A row that fails now stays on the list of missing ones and can be tried again.
                        let row = &part[0];
                        let songs = cloud.search(&format!("{} {}", row.artist, row.name), 20).unwrap_or_default();
                        import::best_match(&row.name, &row.artist, &songs).map(|s| (row.clone(), s.clone())).into_iter().collect()
                    };
                    let name = part[0].name.clone();
                    hub.post(move |app| app.matched(id, uid, found, (at + step).min(count), count, &name));
                }
                if left.fetch_sub(1, Ordering::Relaxed) == 1 {
                    let stopped = cancel.load(Ordering::Relaxed);
                    hub.post(move |app| {
                        if app.import.as_ref().is_some_and(|i| i.id == id) {
                            if stopped {
                                app.end_import(tr("Import zatrzymany. Wklej link ponownie, żeby wznowić.", "Import stopped. Paste the link again to resume.").into());
                            } else {
                                app.finish_import(uid, count);
                            }
                        }
                    });
                }
            });
        }
    }

    fn matched(&mut self, id: u64, uid: u64, found: Vec<(Missing, Song)>, at: usize, count: usize, name: &str) {
        let Some(label) = self.import.as_ref().filter(|i| i.id == id).map(|i| i.label.clone()) else { return };
        self.say(format!("{label}   ·   {at} / {count}   ·   {name}"));
        let Some(list) = self.library.playlist_mut(uid) else { return };
        for (row, mut song) in found {
            list.missing.retain(|m| m.key != row.key);
            song.seed.clear();
            (song.import_key, song.import_position) = (row.key, row.position);
            let place = list.songs.iter().position(|s| s.import_position > row.position).unwrap_or(list.songs.len());
            list.songs.insert(place, song);
        }
        // Writing the whole library after every song of a long list would keep the disk busy.
        if at % 16 == 0 {
            self.save();
        }
    }

    fn finish_import(&mut self, uid: u64, tried: usize) {
        let label = self.import.as_ref().map(|i| i.label.clone()).unwrap_or_default();
        let (songs, missing) = self.library.playlist(uid).map_or((0, 0), |p| (p.songs.len(), p.missing.len()));
        let added = tried.saturating_sub(missing);
        self.end_import(trf!("{label}   ·   Dodano {added}   ·   Na liście {songs}   ·   Do ponowienia {missing}", "{label}   ·   Added {added}   ·   In the list {songs}   ·   To retry {missing}"));
        if let Some(list) = self.library.playlist(uid) {
            self.player.sync(list);
        }
    }

    fn end_import(&mut self, text: String) {
        self.import = None;
        self.say(text);
        self.save();
        if self.home {
            self.go_home(false);
        }
        platform::trim();
    }

    pub fn stop_import(&mut self) {
        if let Some(import) = &self.import {
            import.cancel.store(true, Ordering::Relaxed);
            // Before the list was read there is nothing to wait for.
            if self.toast.ends_with('…') {
                self.end_import(tr("Import zatrzymany. Wklej link ponownie, żeby wznowić.", "Import stopped. Paste the link again to resume.").into());
            }
        }
    }

    // Playback

    fn heard(&mut self, note: Note) {
        self.player.handle(note, &mut self.stats, &self.disk);
        self.tick();
    }

    pub fn toggle(&mut self) {
        self.set_playing(!self.player.wanted);
    }

    pub fn set_playing(&mut self, play: bool) {
        self.player.set_playing(play, &mut self.stats, &self.disk);
    }

    pub fn command(&mut self, command: Command) {
        match command {
            Command::Play => self.set_playing(true),
            Command::Pause => self.set_playing(false),
            Command::Toggle => self.toggle(),
            Command::Next => self.player.skip(1),
            Command::Previous => self.player.skip(-1),
            Command::Stop => {
                self.set_playing(false);
                self.player.seek(0);
            }
            Command::Seek(ms) => self.player.seek(ms),
            Command::Volume(v) => self.set_volume((v * 100.).round() as i32),
            // Windows are the business of the event loop.
            Command::Raise | Command::Quit => {}
        }
        self.tick();
    }

    pub fn set_volume(&mut self, volume: i32) {
        self.library.volume = volume.clamp(0, 100);
        if volume > 0 {
            self.audible = self.library.volume;
        }
        self.player.tune(&self.library);
    }

    /// About twice a second while something plays, and after every change.
    pub fn tick(&mut self) {
        if let Some(song) = self.player.tick(&mut self.stats, &self.disk) {
            for list in &mut self.library.playlists {
                for same in list.songs.iter_mut().filter(|s| s.duration_ms == 0 && s.key() == song.key()) {
                    same.duration_ms = song.duration_ms;
                }
            }
        }
        if let Some(text) = self.player.message.take() {
            // An empty message only takes back what the player said, not the progress of an import.
            if self.import.is_none() && (!text.is_empty() || self.toast.ends_with('…')) {
                self.say(text);
            }
        }
        if self.look_changed.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) {
            self.look_changed = None;
            self.save();
        }
        self.light();
        let (position, duration) = (self.player.snapshot.position_ms, self.player.duration());
        let playing = self.player.playing();
        let song = self.player.current.as_ref();
        if self.library.discord_enabled {
            let cover = song.map(|s| crate::soundcloud::cover_url(&s.image, "t500x500")).unwrap_or_default();
            let track = song.filter(|_| playing).map(|s| (s.name.as_str(), local::artist(&s.artist), cover.as_str()));
            self.discord.update(track, position, duration);
            self.discord_note = if track.is_some() { self.discord.status() } else { discord::PLAY_FIRST };
        }
        if let Some(media) = &mut self.media {
            media.update(&Playing {
                key: song.map(|s| s.key().to_owned()).unwrap_or_default(),
                title: song.map(|s| s.name.clone()).unwrap_or_default(),
                artist: song.map(|s| local::artist(&s.artist).to_owned()).unwrap_or_default(),
                cover: self.cover_file.clone(),
                position_ms: position,
                duration_ms: duration,
                at: Instant::now(),
                playing,
                wanted: self.player.wanted,
                can_next: self.player.can_next(),
                can_prev: self.player.can_prev(),
                volume: self.library.volume as f64 / 100.,
            });
        }
    }

    /// What a tick can change on the screen. While it stays the same there is nothing to paint.
    pub fn visible_state(&self) -> (i64, bool, bool, String, Instant) {
        let player = &self.player;
        (player.snapshot.position_ms / 1000, player.playing(), player.wanted, player.label.clone(), self.toast_since)
    }

    /// When the next tick is needed even if nobody touches the window.
    pub fn next_tick(&self) -> Option<Duration> {
        let busy = self.player.wanted || self.look_changed.is_some();
        busy.then_some(Duration::from_millis(500))
    }

    // Colours

    /// The cover of the current song lights the room behind the glass.
    fn light(&mut self) {
        let image = self.player.current.as_ref().map(|s| s.image.clone()).unwrap_or_default();
        if self.lit == image {
            return;
        }
        self.lit = image.clone();
        self.cover_file = None;
        if image.is_empty() {
            self.lights = None;
            self.relight = Some(true);
        } else {
            self.covers.request(&image, 190, true);
        }
    }

    fn pictured(&mut self, mut done: Done) {
        if let Some(lights) = done.lights.take() {
            self.lights = Some(lights);
            self.cover_file = done.path.clone();
            self.relight = Some(true);
            self.tick();
        }
        self.arrived.push(done);
    }

    pub fn look_changed(&mut self, tint: bool) {
        self.look_changed = Some(Instant::now());
        if tint {
            self.relight = Some(false);
        }
    }

    pub fn reset_look(&mut self) {
        self.library.look = Look::default();
        self.look_changed(true);
    }

    pub fn backdrop(&self) -> ([usize; 2], Vec<u8>) {
        let look = &self.library.look;
        let scene = if look.auto { self.lights.clone().unwrap_or_else(|| Field::scene(None)) } else { Field::scene(Some(look.tint as f64)) };
        scene.backdrop(look)
    }

    /// `pl`, `en` or empty for the language of the system.
    pub fn set_language(&mut self, code: &str) {
        self.library.language = code.into();
        language::choose(code);
        self.preset.clear();
        // An open menu would keep its texts.
        (self.menu, self.dialog) = (None, None);
        // The progress of an import is written anew with the next song.
        if self.import.is_none() {
            self.say(tr("Zmieniono język.", "Language changed."));
        }
        if self.feed_busy {
            self.feed_note = show(CHOOSING).into();
        } else if self.home {
            self.go_home(false);
        }
        self.save();
        self.tick();
    }

    // Equaliser

    pub fn built_in(&self) -> Vec<(&'static str, Vec<f64>)> {
        if self.library.studio {
            return vec![(tr("Wzorzec C", "Reference C"), dsp::REFERENCE.to_vec()), (tr("Płasko", "Flat"), vec![0.; 10])];
        }
        [
            (tr("Płasko", "Flat"), [0., 0., 0., 0., 0., 0.]),
            (tr("Bas", "Bass"), [6., 4., 1., 0., -1., 0.]),
            (tr("Głęboki bas", "Deep bass"), [7., 5., 1., 0., 1., 2.]),
            (tr("Wokal", "Vocal"), [-3., -2., 2., 4., 3., 0.]),
            ("Hip-hop", [5., 3., -2., 1., -1., 4.]),
            (tr("Elektronika", "Electronic"), [5., 3., -2., 0., 3., 5.]),
            ("Rock", [4., 2., -1., -2., 2., 4.]),
            (tr("Pełnia", "Full"), [3., 2., 0., -1., 0., 1.]),
        ]
        .map(|(name, gains)| (name, gains.to_vec()))
        .to_vec()
    }

    pub fn set_gains(&mut self, gains: Vec<f64>, save: bool) {
        *self.library.active_gains_mut() = gains;
        self.player.tune(&self.library);
        if save {
            self.save();
        }
    }

    // Discord

    pub fn share_discord(&mut self, on: bool) {
        self.library.discord_enabled = on;
        if !on {
            self.discord.update(None, 0, 0);
            self.discord_note = discord::OFF;
        }
        self.save();
        self.tick();
    }

    // Lengths of rows on the screen

    pub fn load_lengths(&mut self) {
        let wanted = std::mem::take(&mut self.lengths_wanted);
        if self.lengths_busy || self.import.is_some() || wanted.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut seen = HashSet::new();
        let songs: Vec<Song> = wanted
            .into_iter()
            .filter(|s| self.lengths_retry.get(s.key()).is_none_or(|t| *t <= now) && seen.insert(s.key().to_owned()))
            .take(24)
            .collect();
        if songs.is_empty() {
            return;
        }
        self.lengths_busy = true;
        for song in &songs {
            self.lengths_retry.insert(song.key().to_owned(), now + Duration::from_secs(600));
        }
        let (hub, cloud) = (self.hub.clone(), self.cloud.clone());
        work::thread("lengths", move || {
            let mut found: Vec<Song> = songs.iter().filter(|s| s.is_local()).map(|s| local::read(Path::new(&s.file_path), None)).collect();
            let ids: Vec<&str> = songs.iter().filter(|s| !s.is_local()).map(|s| s.id.as_str()).collect();
            if !ids.is_empty() {
                found.extend(cloud.tracks(&ids).unwrap_or_default());
            }
            hub.post(move |app| {
                app.lengths_busy = false;
                let found: HashMap<String, Song> = found.into_iter().filter(|s| s.duration_ms > 0).map(|s| (s.key().to_owned(), s)).collect();
                if found.is_empty() {
                    return;
                }
                for song in app.library.playlists.iter_mut().flat_map(|p| &mut p.songs) {
                    if let Some(fresh) = found.get(song.key()) {
                        song.update(fresh);
                    }
                }
                app.save();
            });
        });
    }

    pub fn accept_pictures(&mut self, ctx: &Context) {
        for done in std::mem::take(&mut self.arrived) {
            self.covers.accept(ctx, done);
        }
    }

    pub fn close(&mut self) {
        if let Some(import) = &self.import {
            import.cancel.store(true, Ordering::Relaxed);
        }
        self.set_playing(false);
        self.stats.save(&self.disk);
        self.save();
    }
}

fn gather(folder: &Path, files: &mut Vec<PathBuf>, depth: u32) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth > 0 {
                gather(&path, files, depth - 1);
            }
        } else if is_audio(&path) {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_preset_is_reserved_in_both_languages() {
        let (hub, _inbox) = Hub::new(|| {});
        let folder = std::env::temp_dir().join(format!("lunora-presets-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = App::new(folder.clone(), crate::library::open(&folder).unwrap(), hub);
        for (code, studio) in [("pl", false), ("pl", true), ("en", false), ("en", true)] {
            language::choose(code);
            app.library.studio = studio;
            assert!(app.built_in().iter().all(|p| RESERVED.contains(&p.0)), "{code} {studio}");
        }
        app.close();
        drop(app);
        let _ = std::fs::remove_dir_all(folder);
    }
}
