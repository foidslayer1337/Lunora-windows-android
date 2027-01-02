//! What plays now and what plays next.
use std::sync::Arc;
use std::time::Instant;

use crate::audio::{Engine, Event, Snapshot, Status};
use crate::decode::Source;
use crate::dsp::{Controls, Mix, bands};
use crate::language::tr;
use crate::library::{Disk, Library, Playlist, Song, Stats};
use crate::work;

/// Results that come back from other threads.
pub enum Note {
    Engine(Event),
    /// The address of a track, or why there is none.
    Found { ticket: u64, start_ms: i64, result: Result<(Source, String), String> },
}

#[derive(Clone, Copy)]
pub struct Ask {
    pub saver: bool,
    /// The last address stopped working.
    pub fresh: bool,
}

pub type Resolver = Arc<dyn Fn(&Song, Ask) -> Result<(Source, String), String> + Send + Sync>;
type Post = Arc<dyn Fn(Note) + Send + Sync>;

struct Next {
    ticket: u64,
    index: usize,
    label: String,
    source: Option<Source>,
}

pub struct Playback {
    engine: Option<Engine>,
    resolver: Resolver,
    post: Post,
    queue: Vec<Song>,
    index: usize,
    pub owner: Option<u64>,
    pub current: Option<Song>,
    pub wanted: bool,
    failed: bool,
    ended: bool,
    retried: bool,
    ticket: u64,
    issued: u64,
    source: Option<Source>,
    next: Option<Next>,
    warmed: (String, Option<Instant>),
    pub label: String,
    saver: bool,
    controls: Controls,
    run: u64,
    pub snapshot: Snapshot,
    /// Shown to the user, empty when all is well.
    pub message: Option<String>,
    random: u64,
}

pub fn controls(library: &Library) -> Controls {
    Controls { mix: Mix::new(&bands(library.active_gains(), library.eq)), normalize: library.normalize, volume: library.volume as f32 / 100. }
}

impl Playback {
    pub fn new(library: &Library, resolver: Resolver, post: Post) -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Playback {
            engine: None,
            resolver,
            post,
            queue: vec![],
            index: 0,
            owner: None,
            current: None,
            wanted: false,
            failed: false,
            ended: false,
            retried: false,
            ticket: 0,
            issued: 0,
            source: None,
            next: None,
            warmed: Default::default(),
            label: String::new(),
            saver: library.data_saver,
            controls: controls(library),
            run: 0,
            snapshot: Snapshot::default(),
            message: None,
            random: seed | 1,
        }
    }

    fn engine(&mut self) -> &Engine {
        let (controls, post) = (self.controls, self.post.clone());
        self.engine.get_or_insert_with(|| Engine::new(controls, move |e| post(Note::Engine(e))))
    }

    fn issue(&mut self) -> u64 {
        self.issued += 1;
        self.issued
    }

    fn shuffle(&mut self, songs: &mut [Song]) {
        for i in (1..songs.len()).rev() {
            // xorshift is plenty for a playlist.
            self.random ^= self.random << 13;
            self.random ^= self.random >> 7;
            self.random ^= self.random << 17;
            songs.swap(i, (self.random % (i as u64 + 1)) as usize);
        }
    }

    pub fn can_next(&self) -> bool {
        self.current.is_some() && self.index + 1 < self.queue.len()
    }
    pub fn can_prev(&self) -> bool {
        self.current.is_some() && self.index > 0
    }
    pub fn playing(&self) -> bool {
        self.wanted && self.snapshot.status == Status::Playing
    }
    pub fn duration(&self) -> i64 {
        if self.snapshot.duration_ms > 0 { self.snapshot.duration_ms } else { self.current.as_ref().map_or(0, |s| s.duration_ms) }
    }
    pub fn seekable(&self) -> bool {
        self.source.is_some() && self.current.is_some() && self.duration() > 0
    }
    pub fn is_current(&self, song: &Song, owner: Option<u64>) -> bool {
        self.owner == owner && self.current.as_ref().is_some_and(|c| c.key() == song.key())
    }

    pub fn start(&mut self, songs: &[Song], at: usize, owner: Option<&Playlist>) {
        if at >= songs.len() {
            return;
        }
        self.owner = owner.map(|p| p.uid);
        self.queue = songs.to_vec();
        self.index = at;
        if owner.is_some_and(|p| p.shuffle) {
            let mut rest = std::mem::take(&mut self.queue);
            let first = rest.remove(at);
            self.shuffle(&mut rest);
            self.queue = std::iter::once(first).chain(rest).collect();
            self.index = 0;
        }
        self.select(self.index);
    }

    /// Follow a change of the order or of the shuffle switch.
    pub fn reorder(&mut self, list: &Playlist) {
        if self.owner != Some(list.uid) || self.current.is_none() {
            return;
        }
        if list.shuffle {
            let mut rest = self.queue.split_off(self.index + 1);
            self.shuffle(&mut rest);
            self.queue.extend(rest);
        } else {
            self.take_order(list);
        }
        self.drop_next();
    }

    fn take_order(&mut self, list: &Playlist) -> bool {
        let Some(key) = self.current.as_ref().map(|c| c.key().to_owned()) else { return false };
        // The same recording can stand twice on an imported list. The nearest one is meant.
        let places = list.songs.iter().enumerate().filter(|(_, s)| s.key() == key).map(|(i, _)| i);
        let Some(at) = places.min_by_key(|i| i.abs_diff(self.index)) else { return false };
        (self.queue, self.index) = (list.songs.clone(), at);
        true
    }

    /// Follow added and removed songs.
    pub fn sync(&mut self, list: &Playlist) {
        if self.owner != Some(list.uid) || self.current.is_none() {
            return;
        }
        if list.shuffle || !self.take_order(list) {
            let kept: std::collections::HashSet<&str> = list.songs.iter().map(|s| s.key()).collect();
            let known: std::collections::HashSet<String> = self.queue.iter().map(|s| s.key().to_owned()).collect();
            let mut tail = self.queue.split_off(self.index + 1);
            tail.retain(|s| kept.contains(s.key()));
            tail.extend(list.songs.iter().filter(|s| !known.contains(s.key())).cloned());
            self.queue.extend(tail);
        }
        self.drop_next();
    }

    pub fn skip(&mut self, step: i32) {
        if self.current.is_some() {
            self.select(self.index.wrapping_add_signed(step as isize));
        }
    }

    fn select(&mut self, at: usize) {
        let Some(song) = self.queue.get(at).cloned() else { return };
        self.index = at;
        self.retried = false;
        self.label.clear();
        // The prepared track is exactly the one asked for, so it can start at once.
        let ready = self.next.take().filter(|n| n.index == at).and_then(|n| Some((n.source?, n.label)));
        self.current = Some(song);
        self.wanted = true;
        match ready {
            Some((source, label)) => {
                self.ticket = self.issue();
                (self.failed, self.ended) = (false, false);
                self.play(source, label, 0);
            }
            None => self.open(0),
        }
    }

    fn play(&mut self, source: Source, label: String, start_ms: i64) {
        (self.source, self.label) = (Some(source.clone()), label);
        let (ticket, wanted) = (self.ticket, self.wanted);
        self.engine().load(ticket, source, start_ms, wanted);
        self.snapshot = self.engine().snapshot();
    }

    /// Look the current track up and start it.
    fn open(&mut self, start_ms: i64) {
        let Some(song) = self.current.clone() else { return };
        self.ticket = self.issue();
        (self.failed, self.ended, self.source) = (false, false, None);
        if song.is_local() {
            self.message = Some(String::new());
            return self.play(Source::File(song.file_path.into()), String::new(), start_ms);
        }
        if let Some(engine) = &self.engine {
            engine.stop();
        }
        self.snapshot = Snapshot { status: Status::Loading, position_ms: start_ms, ..Default::default() };
        self.message = Some(tr("Łączenie z SoundCloud…", "Connecting to SoundCloud…").into());
        self.find(song, self.ticket, start_ms);
    }

    fn find(&self, song: Song, ticket: u64, start_ms: i64) {
        let (resolver, post) = (self.resolver.clone(), self.post.clone());
        let ask = Ask { saver: self.saver, fresh: self.retried && ticket == self.ticket };
        work::thread("address", move || post(Note::Found { ticket, start_ms, result: resolver(&song, ask) }));
    }

    /// Fetch the address of a song the user may choose next.
    pub fn warm(&mut self, song: Option<&Song>) {
        let Some(song) = song.filter(|s| !s.is_local()) else { return };
        if self.warmed.0 == song.key() && self.warmed.1.is_some_and(|t| t.elapsed().as_secs() < 200) {
            return;
        }
        self.warmed = (song.key().to_owned(), Some(Instant::now()));
        let (resolver, ask, song) = (self.resolver.clone(), Ask { saver: self.saver, fresh: false }, song.clone());
        work::thread("warm", move || drop(resolver(&song, ask)));
    }
    pub fn preview(&mut self, song: Option<&Song>) {
        if !self.wanted {
            self.warm(song);
        }
    }

    fn drop_next(&mut self) {
        if self.next.take().is_some()
            && let Some(engine) = &self.engine
        {
            engine.drop_next();
        }
    }

    pub fn handle(&mut self, note: Note, stats: &mut Stats, disk: &Disk) {
        match note {
            Note::Found { ticket, start_ms, result } if ticket == self.ticket && self.source.is_none() => match result {
                Ok((source, label)) => self.play(source, label, start_ms),
                Err(e) => self.fail(e),
            },
            Note::Found { ticket, result: Ok((source, label)), .. } => {
                if let Some(next) = self.next.as_mut().filter(|n| n.ticket == ticket) {
                    (next.source, next.label) = (Some(source.clone()), label);
                    if let Some(engine) = &self.engine {
                        engine.prepare(ticket, source);
                    }
                }
            }
            // Its own turn will tell why it does not play.
            Note::Found { .. } => {}
            Note::Engine(Event::Started(ticket)) => {
                if ticket == self.ticket {
                    self.message = Some(String::new());
                }
            }
            Note::Engine(Event::Advanced(ticket)) => {
                if let Some(next) = self.next.take_if(|n| n.ticket == ticket) {
                    stats.restart();
                    (self.ticket, self.index, self.source, self.label) = (ticket, next.index, next.source, next.label);
                    self.current = self.queue.get(next.index).cloned();
                    self.retried = false;
                }
            }
            Note::Engine(Event::Ended(ticket)) => {
                if ticket == self.ticket {
                    if let Some(song) = &self.current {
                        let heard = self.snapshot.heard_ms.max(self.engine.as_ref().map_or(0, |e| e.snapshot().heard_ms));
                        stats.progress(song, heard, disk);
                    }
                    stats.restart();
                    stats.save(disk);
                    if self.can_next() {
                        self.skip(1);
                    } else {
                        (self.wanted, self.ended) = (false, true);
                    }
                }
            }
            Note::Engine(Event::Failed(ticket, message)) => {
                if ticket == self.ticket {
                    let song = self.current.clone().unwrap_or_default();
                    // Addresses expire. One fresh one is worth a try, from the same moment.
                    if !song.is_local() && !self.retried {
                        self.retried = true;
                        let at = self.snapshot.position_ms;
                        self.open(if at > 3000 { at } else { 0 });
                    } else {
                        self.fail(message);
                    }
                }
            }
        }
        self.refresh();
    }

    fn fail(&mut self, message: String) {
        if let Some(engine) = &self.engine {
            engine.stop();
        }
        self.next = None;
        (self.failed, self.wanted, self.source) = (true, false, None);
        self.message = Some(message);
    }

    fn refresh(&mut self) {
        if let Some(engine) = &self.engine {
            let now = engine.snapshot();
            // While the address is looked up the engine knows nothing yet.
            if self.source.is_some() {
                self.snapshot = now;
            }
        }
        if self.failed {
            self.snapshot.status = Status::Idle;
        }
    }

    /// Called about twice a second. Returns the length of the current track when it was not known before.
    pub fn tick(&mut self, stats: &mut Stats, disk: &Disk) -> Option<Song> {
        self.refresh();
        if self.snapshot.run != self.run {
            self.run = self.snapshot.run;
            stats.restart();
        }
        if self.playing()
            && let Some(song) = &self.current
        {
            stats.progress(song, self.snapshot.heard_ms, disk);
        }
        let (at, length) = (self.snapshot.position_ms, self.duration());
        if self.playing() && self.can_next() {
            let song = self.queue[self.index + 1].clone();
            if at >= 2500 {
                self.warm(Some(&song));
            }
            if length > 0 && length - at <= 9000 && self.next.is_none() {
                let ticket = self.issue();
                let source = song.is_local().then(|| Source::File(song.file_path.clone().into()));
                if let (Some(engine), Some(source)) = (&self.engine, &source) {
                    engine.prepare(ticket, source.clone());
                } else {
                    self.find(song, ticket, 0);
                }
                self.next = Some(Next { ticket, index: self.index + 1, label: String::new(), source });
            }
        }
        let song = self.current.as_mut().filter(|s| s.duration_ms == 0 && length > 0)?;
        song.duration_ms = length;
        Some(song.clone())
    }

    pub fn set_playing(&mut self, play: bool, stats: &mut Stats, disk: &Disk) {
        if self.current.is_none() || play == self.wanted {
            return;
        }
        if play && (self.failed || self.ended) {
            return self.select(self.index);
        }
        self.wanted = play;
        if !play {
            self.tick(stats, disk);
            stats.save(disk);
            self.message = Some(String::new());
        }
        self.engine().set_playing(play);
    }

    pub fn seek(&mut self, ms: i64) {
        let Some(source) = self.source.clone().filter(|_| self.seekable()) else { return };
        let at = ms.clamp(0, self.duration());
        self.next = None;
        if self.ended {
            (self.ended, self.wanted) = (false, true);
        }
        let label = std::mem::take(&mut self.label);
        self.play(source, label, at);
    }

    pub fn set_saver(&mut self, saver: bool) {
        self.saver = saver;
        self.warmed = Default::default();
        self.drop_next();
    }

    /// Volume, equaliser or levelling changed.
    pub fn tune(&mut self, library: &Library) {
        self.controls = controls(library);
        if let Some(engine) = &self.engine {
            engine.set_controls(self.controls);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn song(id: &str) -> Song {
        Song { name: id.into(), id: id.into(), ..Default::default() }
    }

    struct Bench {
        player: Playback,
        stats: Stats,
        disk: Disk,
        notes: mpsc::Receiver<Note>,
    }

    impl Bench {
        fn new() -> Self {
            unsafe { std::env::set_var("LUNORA_SILENT", "1") };
            let (send, notes) = mpsc::channel();
            let resolver: Resolver = Arc::new(|song, _| Err(format!("nie ma {}", song.id)));
            let folder = std::env::temp_dir().join(format!("lunora-player-{}-{:?}", std::process::id(), std::thread::current().id()));
            Bench {
                player: Playback::new(&Library::default(), resolver, Arc::new(move |n| drop(send.send(n)))),
                stats: Stats::open(&folder, Default::default()),
                disk: Disk::new(),
                notes,
            }
        }
        fn step(&mut self) {
            if let Ok(note) = self.notes.recv_timeout(Duration::from_millis(100)) {
                self.player.handle(note, &mut self.stats, &self.disk);
            }
            self.player.tick(&mut self.stats, &self.disk);
        }
        fn names(&self) -> String {
            self.player.queue.iter().map(|s| s.id.as_str()).collect::<Vec<_>>().join(" ")
        }
    }

    #[test]
    fn queue_follows_the_playlist() {
        let mut b = Bench::new();
        let mut list = Playlist::named("L");
        list.songs = ["1", "2", "3", "4"].map(song).to_vec();
        b.player.start(&list.songs, 1, Some(&list));
        assert_eq!((b.player.index, b.player.can_next(), b.player.can_prev()), (1, true, true));
        list.songs.swap(1, 2);
        b.player.sync(&list);
        assert_eq!((b.names().as_str(), b.player.index), ("1 3 2 4", 2));
        list.songs.remove(2);
        b.player.sync(&list);
        assert_eq!(b.names(), "1 3 2 4", "the removed song plays on");
        list.songs.push(song("5"));
        b.player.sync(&list);
        assert_eq!(b.names(), "1 3 2 4 5");
        list.shuffle = true;
        list.songs.push(song("2"));
        b.player.reorder(&list);
        assert!(b.names().starts_with("1 3 2 "));
        list.shuffle = false;
        b.player.reorder(&list);
        assert_eq!((b.names().as_str(), b.player.index), ("1 3 4 5 2", 4));
    }

    #[test]
    fn a_track_that_cannot_be_found_reports_why() {
        let mut b = Bench::new();
        b.player.start(&[song("7")], 0, None);
        assert_eq!(b.player.message.take().unwrap(), "Łączenie z SoundCloud…");
        b.step();
        assert_eq!(b.player.message.take().unwrap(), "nie ma 7");
        assert!(!b.player.wanted && b.player.current.is_some());
    }

    #[test]
    fn local_files_follow_each_other() {
        let dir = std::env::temp_dir().join(format!("lunora-queue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<Song> = ["a", "b"]
            .iter()
            .map(|name| {
                let path = dir.join(format!("{name}.wav"));
                let frames = 8000u32 * 9 / 10;
                let mut data = b"RIFF\x64\x38\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data".to_vec();
                data.extend((frames * 2).to_le_bytes());
                data.resize(data.len() + frames as usize * 2, 0);
                std::fs::write(&path, data).unwrap();
                Song { name: name.to_string(), file_path: path.to_string_lossy().into(), ..Default::default() }
            })
            .collect();
        let mut b = Bench::new();
        b.player.start(&files, 0, None);
        let begin = Instant::now();
        while b.player.wanted && begin.elapsed() < Duration::from_secs(8) {
            b.step();
        }
        assert_eq!(b.player.current.as_ref().unwrap().name, "b", "{:?}", b.player.message);
        assert!(b.player.ended && b.player.current.as_ref().unwrap().duration_ms == 900);
        assert!((1200..=1900).contains(&b.stats.total), "{}", b.stats.total);
        // Playing again starts the last track from the beginning.
        b.player.set_playing(true, &mut b.stats, &b.disk);
        assert!(b.player.wanted && b.player.snapshot.position_ms == 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
