//! The player engine. One thread decodes each track ahead of time, one thread feeds the sound card.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::decode::{Decoder, Source};
use crate::dsp::{Chain, Controls};
use crate::output::Output;
use crate::work;

/// Sound kept ready by the decoder.
const AHEAD_MS: usize = 700;
/// Sound handed to the sound card. Short enough for the volume slider to feel instant.
const TARGET_MS: usize = 110;
const TICK: Duration = Duration::from_millis(35);
/// A paused player gives the sound card back.
const REST: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Sound of this track reached the speakers.
    Started(u64),
    /// The prepared next track took over without a gap.
    Advanced(u64),
    Ended(u64),
    Failed(u64, String),
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Status {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Snapshot {
    pub status: Status,
    /// Changes with every new track and every seek.
    pub run: u64,
    pub position_ms: i64,
    pub duration_ms: i64,
    /// Sound played in this run.
    pub heard_ms: i64,
    pub pulse: f32,
}

#[derive(Default)]
struct Buffer {
    rate: u32,
    duration_ms: i64,
    samples: VecDeque<f32>,
    done: bool,
    error: Option<String>,
}

struct Deck {
    ticket: u64,
    start_ms: i64,
    buffer: Mutex<Buffer>,
    changed: Condvar,
    cancel: Arc<AtomicBool>,
}

impl Deck {
    fn spawn(ticket: u64, source: Source, start_ms: i64, shared: Arc<Shared>) -> Arc<Deck> {
        let deck = Arc::new(Deck { ticket, start_ms, buffer: Default::default(), changed: Condvar::new(), cancel: Default::default() });
        let own = deck.clone();
        work::thread("decoder", move || {
            if let Err(e) = own.decode(&source, &shared) {
                let mut buffer = own.buffer.lock().unwrap();
                buffer.error = Some(e);
                buffer.done = true;
            }
            shared.wake.notify_all();
        });
        deck
    }

    fn decode(&self, source: &Source, shared: &Shared) -> Result<(), String> {
        let mut decoder = Decoder::open(source, self.start_ms, &self.cancel)?;
        {
            let mut buffer = self.buffer.lock().unwrap();
            buffer.rate = decoder.rate;
            buffer.duration_ms = decoder.duration_ms;
        }
        let limit = decoder.rate as usize * 2 * AHEAD_MS / 1000;
        let mut block = Vec::new();
        let mut announced = false;
        loop {
            block.clear();
            let more = decoder.next(&mut block)?;
            let mut buffer = self.buffer.lock().unwrap();
            while buffer.samples.len() > limit && !self.cancel.load(Ordering::Relaxed) {
                buffer = self.changed.wait_timeout(buffer, Duration::from_secs(1)).unwrap().0;
            }
            if self.cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            buffer.samples.extend(&block);
            buffer.done = !more;
            if !announced && buffer.samples.len() > limit / 3 {
                announced = true;
                shared.wake.notify_all();
            }
            if !more {
                return Ok(());
            }
        }
    }

    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.changed.notify_all();
    }
}

struct State {
    current: Option<Arc<Deck>>,
    next: Option<Arc<Deck>>,
    run: u64,
    playing: bool,
    controls: Controls,
    snapshot: Snapshot,
    quit: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

pub struct Engine {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Engine {
    pub fn new(controls: Controls, events: impl Fn(Event) + Send + 'static) -> Self {
        let state = State { current: None, next: None, run: 0, playing: false, controls, snapshot: Snapshot::default(), quit: false };
        let shared = Arc::new(Shared { state: Mutex::new(state), wake: Condvar::new() });
        let own = shared.clone();
        let thread = work::thread("audio", move || run(&own, &events));
        Engine { shared, thread }
    }

    fn change(&self, edit: impl FnOnce(&mut State)) {
        edit(&mut self.shared.state.lock().unwrap());
        self.shared.wake.notify_all();
    }

    /// Replace what is playing. A seek is a new start of the same track.
    pub fn load(&self, ticket: u64, source: Source, start_ms: i64, playing: bool) {
        let deck = Deck::spawn(ticket, source, start_ms, self.shared.clone());
        self.change(|s| {
            let duration_ms = s.current.as_ref().filter(|c| c.ticket == ticket).map_or(0, |_| s.snapshot.duration_ms);
            for old in [s.current.replace(deck), s.next.take()].into_iter().flatten() {
                old.stop();
            }
            s.run += 1;
            s.playing = playing;
            s.snapshot = Snapshot { status: Status::Loading, run: s.run, position_ms: start_ms, duration_ms, ..Default::default() };
        });
    }

    /// Decode the beginning of the next track while this one still plays.
    pub fn prepare(&self, ticket: u64, source: Source) {
        let deck = Deck::spawn(ticket, source, 0, self.shared.clone());
        self.change(|s| {
            if let Some(old) = s.next.replace(deck) {
                old.stop();
            }
        });
    }

    pub fn drop_next(&self) {
        self.change(|s| {
            if let Some(old) = s.next.take() {
                old.stop();
            }
        });
    }

    pub fn stop(&self) {
        self.change(|s| {
            for old in [s.current.take(), s.next.take()].into_iter().flatten() {
                old.stop();
            }
            s.run += 1;
            s.playing = false;
            s.snapshot = Snapshot { run: s.run, ..Default::default() };
        });
    }

    pub fn set_playing(&self, playing: bool) {
        self.change(|s| s.playing = playing);
    }

    pub fn set_controls(&self, controls: Controls) {
        self.shared.state.lock().unwrap().controls = controls;
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.state.lock().unwrap().snapshot
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
        self.change(|s| s.quit = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared, events: &(impl Fn(Event) + Send)) {
    let mut output: Option<Output> = None;
    let mut chain: Option<Chain> = None;
    let mut block: Vec<f32> = Vec::new();
    let (mut run, mut ticket, mut written) = (0, 0, 0usize);
    let (mut sounding, mut announced) = (false, false);
    let mut quiet_since = Instant::now();
    let mut device_errors = 0;
    loop {
        let state = shared.state.lock().unwrap();
        if state.quit {
            return;
        }
        let (deck, playing, controls) = (state.current.clone(), state.playing, state.controls);
        if state.run != run {
            run = state.run;
            written = 0;
            announced = false;
            if let Some(out) = &mut output {
                out.flush();
            }
            sounding = false;
            if let Some(chain) = &mut chain {
                chain.fade_in();
                if deck.as_ref().is_some_and(|d| d.ticket != ticket) {
                    chain.next_track();
                }
            }
            ticket = deck.as_ref().map_or(0, |d| d.ticket);
        }
        let Some(deck) = deck else {
            // Nothing to play. Sleep until there is, and give the sound card back after a while.
            if output.is_some() && quiet_since.elapsed() > REST {
                (output, chain) = (None, None);
            }
            let rest = if output.is_some() { REST } else { Duration::from_secs(3600) };
            drop(shared.wake.wait_timeout(state, rest).unwrap());
            continue;
        };
        if !playing {
            drop(state);
            if sounding && let (Some(out), Some(chain)) = (&mut output, &mut chain) {
                // Let the last samples fade, so a pause does not click.
                let frames = chain.rate as usize / 50;
                block.clear();
                {
                    let mut buffer = deck.buffer.lock().unwrap();
                    let count = (frames * 2).min(buffer.samples.len());
                    block.extend(buffer.samples.drain(..count));
                }
                chain.process(&mut block, &Controls { volume: 0., ..controls });
                written += block.len() / 2;
                let _ = out.write(&block);
                while out.pending() > 0 && quiet_since.elapsed() < Duration::from_millis(400) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                out.pause();
                sounding = false;
                quiet_since = Instant::now();
            }
            let mut state = shared.state.lock().unwrap();
            if state.run != run || state.playing || state.quit {
                continue;
            }
            {
                let buffer = deck.buffer.lock().unwrap();
                let snapshot = &mut state.snapshot;
                snapshot.status = Status::Paused;
                snapshot.pulse = 0.;
                if buffer.duration_ms > 0 {
                    snapshot.duration_ms = buffer.duration_ms;
                }
            }
            if quiet_since.elapsed() >= REST {
                (output, chain) = (None, None);
            }
            let rest = if output.is_some() { REST } else { Duration::from_secs(3600) };
            drop(shared.wake.wait_timeout(state, rest).unwrap());
            continue;
        }
        drop(state);
        quiet_since = Instant::now();

        let (rate, duration_ms, ready, done, error) = {
            let mut buffer = deck.buffer.lock().unwrap();
            (buffer.rate, buffer.duration_ms, buffer.samples.len() / 2, buffer.done, if buffer.samples.is_empty() { buffer.error.take() } else { None })
        };
        let pending = output.as_ref().map_or(0, |o| if sounding { o.pending() } else { 0 });
        if let Some(e) = error {
            if finish(shared, run) {
                events(Event::Failed(deck.ticket, e));
            }
            continue;
        }
        if done && ready == 0 {
            let mut state = shared.state.lock().unwrap();
            if state.run != run {
                continue;
            }
            if let Some(next) = state.next.take() {
                // The tail of the old track is still in the sound card. The new one simply follows.
                run += 1;
                state.run = run;
                ticket = next.ticket;
                state.snapshot = Snapshot { status: Status::Loading, run, ..Default::default() };
                state.current = Some(next);
                drop(state);
                (written, announced) = (0, true);
                if let Some(chain) = &mut chain {
                    chain.next_track();
                }
                events(Event::Advanced(ticket));
                continue;
            }
            if pending == 0 {
                drop(state);
                if let Some(out) = &mut output {
                    out.flush();
                }
                sounding = false;
                if finish(shared, run) {
                    events(Event::Ended(deck.ticket));
                }
                continue;
            }
            state.snapshot.position_ms = deck.start_ms + (written.saturating_sub(pending) * 1000 / rate.max(1) as usize) as i64;
            drop(shared.wake.wait_timeout(state, TICK).unwrap());
            continue;
        }

        // Wait for a little sound first, so the start does not stutter.
        let enough = done || ready >= rate as usize * 150 / 1000 || sounding && ready > 0;
        if rate > 0 && enough {
            let changed = output.as_ref().is_some_and(|o| o.rate() != rate);
            if changed && pending > 0 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            if changed || output.as_ref().is_some_and(Output::lost) {
                output = None;
            }
            if output.is_none() {
                sounding = false;
                match Output::open(rate) {
                    Ok(out) => {
                        output = Some(out);
                        device_errors = 0;
                        if chain.as_ref().is_none_or(|c| c.rate != rate) {
                            chain = Some(Chain::new(rate, 2, &controls));
                        }
                    }
                    Err(e) => {
                        device_errors += 1;
                        if device_errors > 4 {
                            device_errors = 0;
                            if finish(shared, run) {
                                events(Event::Failed(deck.ticket, e));
                            }
                        } else {
                            std::thread::sleep(Duration::from_millis(300));
                        }
                        continue;
                    }
                }
            }
            let (Some(out), Some(chain)) = (&mut output, &mut chain) else { continue };
            let room = (rate as usize * TARGET_MS / 1000).saturating_sub(pending);
            let frames = room.min(ready);
            if frames > 0 {
                block.clear();
                block.extend(deck.buffer.lock().unwrap().samples.drain(..frames * 2));
                deck.changed.notify_all();
                chain.process(&mut block, &controls);
                // An error here means the device is gone. The next turn opens the new one.
                if out.write(&block).and_then(|_| if sounding { Ok(()) } else { out.start() }).is_err() {
                    output = None;
                    sounding = false;
                    continue;
                }
                sounding = true;
                written += frames;
            }
        }
        let mut state = shared.state.lock().unwrap();
        if state.run != run || state.quit {
            continue;
        }
        let pending = output.as_ref().map_or(0, |o| if sounding { o.pending() } else { 0 });
        let heard = (written.saturating_sub(pending) * 1000 / rate.max(1) as usize) as i64;
        let waiting = !sounding || ready == 0 && pending == 0;
        state.snapshot = Snapshot {
            status: if waiting { Status::Loading } else { Status::Playing },
            run,
            position_ms: deck.start_ms + heard,
            duration_ms: if duration_ms > 0 { duration_ms } else { state.snapshot.duration_ms },
            heard_ms: heard,
            pulse: chain.as_ref().map_or(0., |c| c.pulse),
        };
        if sounding && !announced {
            announced = true;
            drop(state);
            events(Event::Started(deck.ticket));
            state = shared.state.lock().unwrap();
            if state.run != run || state.quit {
                continue;
            }
        }
        drop(shared.wake.wait_timeout(state, TICK).unwrap());
    }
}

/// The track is over. Returns false when another one was chosen in the meantime.
fn finish(shared: &Shared, run: u64) -> bool {
    let mut state = shared.state.lock().unwrap();
    if state.run != run {
        return false;
    }
    if let Some(old) = state.current.take() {
        old.stop();
    }
    state.playing = false;
    state.snapshot.status = Status::Idle;
    state.snapshot.pulse = 0.;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::Mix;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::mpsc;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lunora-audio-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wav(path: &Path, seconds: f32, rate: u32) {
        let frames = (seconds * rate as f32) as u32;
        let mut data = vec![];
        data.extend(b"RIFF");
        data.extend((36 + frames * 4).to_le_bytes());
        data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        data.extend(rate.to_le_bytes());
        data.extend((rate * 4).to_le_bytes());
        data.extend(b"\x04\0\x10\0data");
        data.extend((frames * 4).to_le_bytes());
        for i in 0..frames {
            // The value tells the position, so a test can check where a seek landed.
            data.extend((((i as f32 / frames as f32) * 20000.) as i16).to_le_bytes().repeat(2));
        }
        std::fs::File::create(path).unwrap().write_all(&data).unwrap();
    }

    fn controls() -> Controls {
        Controls { mix: Mix::default(), normalize: false, volume: 0.5 }
    }

    fn engine() -> (Engine, mpsc::Receiver<Event>) {
        // No sound card is needed. This output only keeps time.
        unsafe { std::env::set_var("LUNORA_SILENT", "1") };
        let (send, receive) = mpsc::channel();
        (Engine::new(controls(), move |e| drop(send.send(e))), receive)
    }

    const WAIT: Duration = Duration::from_secs(6);

    #[test]
    fn plays_two_tracks_without_a_gap_then_ends() {
        let dir = folder("gapless");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        wav(&a, 0.8, 44100);
        wav(&b, 0.5, 44100);
        let (engine, events) = engine();
        let start = Instant::now();
        engine.load(1, Source::File(a), 0, true);
        engine.prepare(2, Source::File(b));
        assert_eq!(events.recv_timeout(WAIT), Ok(Event::Started(1)));
        assert_eq!(events.recv_timeout(WAIT), Ok(Event::Advanced(2)));
        assert_eq!(events.recv_timeout(WAIT), Ok(Event::Ended(2)));
        let took = start.elapsed().as_millis();
        assert!((1250..1900).contains(&took), "{took} ms");
        assert_eq!(engine.snapshot().status, Status::Idle);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pause_seek_and_errors() {
        let dir = folder("pause");
        let a = dir.join("a.wav");
        wav(&a, 20., 48000);
        let (engine, events) = engine();
        engine.load(1, Source::File(a.clone()), 0, true);
        assert_eq!(events.recv_timeout(WAIT), Ok(Event::Started(1)));
        std::thread::sleep(Duration::from_millis(400));
        engine.set_playing(false);
        std::thread::sleep(Duration::from_millis(250));
        let paused = engine.snapshot();
        assert_eq!((paused.status, paused.duration_ms), (Status::Paused, 20000));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(engine.snapshot().position_ms, paused.position_ms);
        assert!((300..800).contains(&paused.position_ms), "{}", paused.position_ms);
        engine.load(1, Source::File(a), 15000, true);
        assert_eq!(events.recv_timeout(WAIT), Ok(Event::Started(1)));
        std::thread::sleep(Duration::from_millis(300));
        let there = engine.snapshot().position_ms;
        assert!((15100..15700).contains(&there), "{there}");
        engine.load(3, Source::File(dir.join("missing.mp3")), 0, true);
        assert!(matches!(events.recv_timeout(WAIT), Ok(Event::Failed(3, _))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn read_all(source: &Source, at_ms: i64) -> (Decoder, Vec<f32>) {
        let mut decoder = Decoder::open(source, at_ms, &Default::default()).unwrap();
        let mut out = vec![];
        while decoder.next(&mut out).unwrap() {}
        (decoder, out)
    }

    #[test]
    fn seek_is_exact() {
        let dir = folder("seek");
        let a = dir.join("a.wav");
        wav(&a, 10., 44100);
        let (_, out) = read_all(&Source::File(a), 5000);
        assert_eq!(out.len() / 2, 220500);
        assert!((out[0] * 32768. - 10000.).abs() < 3., "{}", out[0] * 32768.);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Every format from the file dialog. Needs ffmpeg to make the samples.
    #[test]
    fn formats_decode_and_seek() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("ffmpeg is missing, formats were not checked");
            return;
        }
        let dir = folder("formats");
        for (name, codec) in [("a.mp3", "libmp3lame"), ("a.flac", "flac"), ("a.ogg", "libvorbis"), ("a.opus", "libopus"), ("a.m4a", "aac"), ("alac.m4a", "alac"), ("a.wav", "pcm_s24le"), ("a.aiff", "pcm_s16be"), ("a.aac", "aac"), ("a.webm", "libopus")] {
            let path = dir.join(name);
            let made = Command::new("ffmpeg")
                .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=660:duration=6", "-ac", "2", "-c:a", codec])
                .arg(&path)
                .output()
                .unwrap();
            if !made.status.success() {
                eprintln!("ffmpeg cannot make {name}");
                continue;
            }
            for (at, seconds) in [(0, 6.), (4000, 2.)] {
                let (decoder, out) = read_all(&Source::File(path.clone()), at);
                let length = out.len() as f64 / 2. / decoder.rate as f64;
                assert!((length - seconds).abs() < 0.12, "{name} from {at} ms: {length:.3} s");
                let loud = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
                assert!(loud > 0.03, "{name} is silent");
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The kind of stream SoundCloud sends, from a small local server.
    #[test]
    fn fragmented_stream_plays_from_the_middle() {
        let dir = folder("hls");
        let made = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=500:duration=25", "-ac", "2", "-c:a", "aac", "-b:a", "160k"])
            .args(["-f", "hls", "-hls_time", "10", "-hls_playlist_type", "vod", "-hls_segment_type", "fmp4"])
            .arg(dir.join("list.m3u8"))
            .output();
        if !made.is_ok_and(|m| m.status.success()) {
            eprintln!("ffmpeg is missing, the stream was not checked");
            return;
        }
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/list.m3u8", server.local_addr().unwrap());
        let root = dir.clone();
        std::thread::spawn(move || {
            for mut client in server.incoming().flatten() {
                let root = root.clone();
                std::thread::spawn(move || {
                    use std::io::BufRead;
                    let mut lines = std::io::BufReader::new(client.try_clone().unwrap()).lines().map_while(Result::ok);
                    let Some(first) = lines.next() else { return };
                    lines.find(|l| l.is_empty());
                    let data = std::fs::read(root.join(first.split(' ').nth(1).unwrap().trim_start_matches('/'))).unwrap_or_default();
                    let _ = write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
                    let _ = client.write_all(&data);
                });
            }
        });
        let hls = Arc::new(crate::stream::Hls::load(&address, false).unwrap());
        assert!((24900..25200).contains(&hls.duration_ms()), "{}", hls.duration_ms());
        for (at, seconds) in [(0, 25.), (12000, 13.), (24000, 1.)] {
            let (decoder, out) = read_all(&Source::Stream(hls.clone()), at);
            let length = out.len() as f64 / 2. / decoder.rate as f64;
            assert!((length - seconds).abs() < 0.12, "from {at} ms: {length:.3} s");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
